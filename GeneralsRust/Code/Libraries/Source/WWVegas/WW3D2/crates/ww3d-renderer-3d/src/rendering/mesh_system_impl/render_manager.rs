#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::{bind_cache::StageResources, *};
use crate::material_system::ColorSourceType;
use crate::rendering::wgpu_renderer::wgpu_pipeline_manager::OcclusionMaskLayer;
use std::borrow::Cow;

/// C++ `WW3DAssetManager::Get_Texture` parity (W3DAssetManager.cpp:127-225):
/// resolves a W3D pass-texture name to a hydrated `TextureClass` (decoded
/// RGBA8 pixels). The host installs an archive-backed implementation; the mesh
/// manager defers to it when a pass texture carries only its W3D name, then
/// uploads the returned pixels through the same first-bind path as CPU-only
/// pass textures.
/// Native resolvers remain shareable; browser resolvers may capture the owning
/// device and queue without asserting that browser handles are thread-safe.
#[cfg(not(target_arch = "wasm32"))]
pub type MeshPassTextureProvider = Box<dyn Fn(&str) -> Option<TextureClass> + Send + Sync>;
#[cfg(target_arch = "wasm32")]
pub type MeshPassTextureProvider = Box<dyn Fn(&str) -> Option<TextureClass>>;

#[derive(Clone)]
pub struct PreparedMeshModel {
    rounded_stone: Option<Arc<PreparedMeshModel>>,
    stone_mask: u32,
    vertex_buffer: Arc<wgpu::Buffer>,
    index_buffer: Option<Arc<wgpu::Buffer>>,
    vertex_count: u32,
    index_count: u32,
    material_passes: Vec<MaterialPassClass>,
    is_skinned: bool,
    source_revision: u64,
    /// Index ranges for each material pass (start_index, count)
    /// Maps pass index to (start_index, index_count) for filtering draw calls
    pass_index_ranges: Vec<(u32, u32)>,
    /// Model-space positions numbered like `vertex_buffer`, and the index
    /// stream of `index_buffer`: the CPU geometry the sorting renderer's
    /// per-triangle depth sort reads (C++ sorting vertex/index buffers).
    positions: Arc<[glam::Vec3]>,
    influences: Arc<[([u32; 4], [f32; 4])]>,
    indices: Arc<[u32]>,
    /// Model-space bounding sphere (xyz center, w radius) for GPU frustum
    /// culling. Skinned models carry a conservatively expanded radius so
    /// limbs, deaths and prone poses never clip at the screen edge.
    pub(crate) local_sphere: [f32; 4],
}

fn bounding_sphere(positions: &[glam::Vec3], skinned: bool) -> [f32; 4] {
    if positions.is_empty() {
        return [0.0, 0.0, 0.0, -1.0];
    }
    let mut center = glam::Vec3::ZERO;
    for p in positions {
        center += *p;
    }
    center /= positions.len() as f32;
    let mut radius = 0.0f32;
    for p in positions {
        radius = radius.max((*p - center).length());
    }
    if skinned {
        radius = (radius * 2.0).max(radius + 8.0);
    }
    [center.x, center.y, center.z, radius]
}

/// Flatten only the triangles owned by each material batch. The source face
/// IDs remain in `MeshModelClass`; sorting the GPU index stream by material
/// gives WGPU a contiguous draw range without changing source geometry or
/// vertex identities (important for animation and collision).
pub(super) fn material_batch_index_data(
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
fn stone_texture(name: &str) -> bool {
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
fn round_stones(data: &[f32], indices: &[u32], coastal: bool) -> Option<(Vec<f32>, Vec<u32>)> {
    const STRIDE: usize = 14; // position, normal, four UV pairs
    let mut vertices = data.to_vec();
    let mut faces = Vec::with_capacity(indices.len() * 4);
    let mut normals = std::collections::HashMap::new();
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
    let mut edges = std::collections::HashMap::new();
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
        let mut ring = std::collections::HashMap::new();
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
                if p.y < floor { rounded.y = p.y; }
                v[..3].copy_from_slice(&rounded.to_array());
            }
        }
    }
    Some((vertices, faces))
}

impl PreparedMeshModel {
    fn frommodel(device: &wgpu::Device, model: &MeshModelClass) -> W3dResult<Self> {
        let is_skinned = model.is_skinned();

        // The WGPU compatibility layouts always expose a normal and four UV
        // channels (the same layout used by the normal and projected-shroud
        // shaders).  The old variable-width packing only emitted authored
        // channels, so a mesh without UVs or with fewer than four channels
        // made the GPU read subsequent vertices as attributes.  Keep the
        // source data faithful while padding absent channels with the same
        // defaults as MeshModelClass::create_wgpu_buffers.
        const MAX_VERTEX_UV_SETS: usize = 4;
        let mut stride = 3 + 3 + (MAX_VERTEX_UV_SETS * 2);
        if is_skinned {
            stride += 8; // 4 indices + 4 weights as floats
        }

        let mut vertex_data: Vec<f32> = Vec::with_capacity(model.vertices.len() * stride);
        let mut influences = Vec::with_capacity(if is_skinned { model.vertices.len() } else { 0 });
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
        let upload = |vertex_data: &[f32], index_data: Vec<u32>, stone_mask: u32,
                      material_passes: Vec<MaterialPassClass>, pass_index_ranges: Vec<(u32, u32)>| {
            let vertex_buffer = if vertex_data.is_empty() {
                Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Empty Mesh Vertex Buffer"),
                    size: 4,
                    usage: wgpu::BufferUsages::VERTEX,
                    mapped_at_creation: false,
                }))
            } else {
                Arc::new(
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Mesh Vertex Buffer"),
                        contents: bytemuck::cast_slice(vertex_data),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                )
            };

            let (index_buffer, index_count) = if index_data.is_empty() {
                (None, 0)
            } else {
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Mesh Index Buffer"),
                    contents: bytemuck::cast_slice(&index_data),
                    usage: wgpu::BufferUsages::INDEX,
                });
                (Some(Arc::new(buffer)), index_data.len() as u32)
            };
            let positions: Arc<[glam::Vec3]> =
                vertex_data.chunks_exact(stride).map(Vec3::from_slice).collect();
            let local_sphere = bounding_sphere(&positions, is_skinned);
            Self {
                rounded_stone: None,
                stone_mask,
                vertex_buffer,
                index_buffer,
                vertex_count: (vertex_data.len() / stride) as u32,
                index_count,
                material_passes,
                is_skinned,
                source_revision: model.revision(),
                pass_index_ranges,
                positions,
                influences: Arc::clone(&influences),
                indices: Arc::from(index_data),
                local_sphere,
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
                let ranges = pass_index_ranges.iter().map(|&(start, len)| (start * 4, len * 4)).collect();
                let snow = ["rocksnow", "lsclusters", "mscluster", "sscluster"].iter().any(|id| name.contains(id));
                let mask = (1 << 13) | (u32::from(snow) << 14) | (u32::from(coastal) << 15);
                Arc::new(upload(&v, i, mask, material_passes.clone(), ranges))
            })
        });
        let mut prepared = upload(&vertex_data, index_data, 0, material_passes, pass_index_ranges);
        prepared.rounded_stone = rounded;
        Ok(prepared)
    }
}

/// C++ MissingTexture::_Init (missingtexture.cpp:74): an unresolvable texture
/// binds `0x7FFF00FF` (A8R8G8B8) — opaque magenta — never white.
pub(crate) const MISSING_TEXTURE_PIXEL: [u8; 4] = [255, 0, 255, 255];

struct MeshFallbackTextures {
    _texture_2d: Arc<wgpu::Texture>,
    view_2d: Arc<wgpu::TextureView>,
    _texture_cube: Arc<wgpu::Texture>,
    view_cube: Arc<wgpu::TextureView>,
}

// Store two transforms per instance followed by the distinct palettes.
// Normals consume only XYZ, leaving normal[3].w free for an exact matrix
// offset (at most 4096). Reuse identical poses without rounding animation
// time or changing the transforms of soldiers with independent controls.
fn pack_skin_instances(meshes: &[Arc<MeshClass>], records: &mut Vec<Mat4>) {
    let header = 2 * meshes.len();
    records.clear();
    records.reserve(header + meshes.len() * meshes[0].bone_palette.len());
    records.resize(header, Mat4::IDENTITY);
    let mut recent = [0usize; 4];
    for (i, mesh) in meshes.iter().enumerate() {
        let pose = mesh.bone_palette.as_slice();
        let offset = recent.iter().copied().find(|&start| {
            start != 0 && records[start..start + pose.len()] == *pose
        }).unwrap_or_else(|| {
            let start = records.len();
            records.extend_from_slice(pose);
            start
        });
        if recent[0] != offset {
            recent.rotate_right(1);
            recent[0] = offset;
        }
        let mut normal = mesh.transform.inverse().transpose();
        normal.w_axis.w = offset as f32;
        normal.x_axis.w = mesh.presentation_opacity();
        records[2 * i] = mesh.transform;
        records[2 * i + 1] = normal;
    }
}

#[derive(Default)]
pub struct RenderPassResources {
    skin_records: Vec<Mat4>,
    skin_stride: u32,
    skin_count: u32,
    skin_palette_len: u32,
    rigid_uv: Option<crate::rendering::wgpu_renderer::wgpu_material_binds::PassUvBinding>,
    projected_uv: Option<crate::rendering::wgpu_renderer::wgpu_material_binds::PassUvBinding>,
    buffers: Vec<Arc<wgpu::Buffer>>,
    command_state: ConsecutiveCommandState<wgpu::RenderPipeline, wgpu::BindGroup>,
    // Slot zero and the index buffer are always bound as full slices.
    vertex_zero: Option<Arc<wgpu::Buffer>>,
    index: Option<(Arc<wgpu::Buffer>, wgpu::IndexFormat)>,
    /// Single CameraUniform slice staged once per render pass and shared across
    /// every mesh draw in that pass.
    camera_slice: Option<crate::rendering::frame_uniform_arena::FrameUniformSlice>,
    /// Active indirect batch for the mesh being drawn: the draw consumes the
    /// compute-culled dense instance span and the batch's indirect args.
    indirect_batch: Option<super::IndirectBatchDraw>,
}

// Match the four mesh slots. The dynamic offsets are part of the binding:
// two meshes can share a uniform arena page but use different slices.
// Keeping the handles here also prevents address reuse across mesh clears.
struct ConsecutiveCommandState<P, G> {
    pipeline: Option<Arc<P>>,
    groups: [Option<(Arc<G>, [Option<u32>; 2])>; 4],
}

impl<P, G> Default for ConsecutiveCommandState<P, G> {
    fn default() -> Self {
        Self { pipeline: None, groups: Default::default() }
    }
}

impl<P, G> ConsecutiveCommandState<P, G> {
    fn pipeline_needs_set(&mut self, pipeline: &Arc<P>) -> bool {
        if self.pipeline.as_ref().is_some_and(|old| Arc::ptr_eq(old, pipeline)) {
            return false;
        }
        self.pipeline = Some(Arc::clone(pipeline));
        self.groups = Default::default();
        true
    }

    fn group_needs_set(&mut self, slot: u32, group: &Arc<G>, offsets: &[u32]) -> bool {
        let Some(bound) = self.groups.get_mut(slot as usize) else { return true };
        if offsets.len() > 2 {
            *bound = None;
            return true;
        }
        let key = [offsets.first().copied(), offsets.get(1).copied()];
        if let Some((old, previous)) = bound {
            if Arc::ptr_eq(old, group) {
                return std::mem::replace(previous, key) != key;
            }
        }
        *bound = Some((Arc::clone(group), key));
        true
    }
}

impl RenderPassResources {
    fn clear(&mut self) {
        self.buffers.clear();
    }

    fn invalidate_command_state(&mut self) {
        self.command_state = ConsecutiveCommandState::default();
        self.vertex_zero = None;
        self.index = None;
    }

    fn set_vertex_buffer(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        slot: u32,
        buffer: Arc<wgpu::Buffer>,
    ) {
        if slot == 0 && self.vertex_zero.as_ref().is_some_and(|old| Arc::ptr_eq(old, &buffer)) {
            return;
        }
        render_pass.set_vertex_buffer(slot, buffer.slice(..));
        if slot == 0 {
            self.vertex_zero = Some(buffer);
        } else {
            self.buffers.push(buffer);
        }
    }

    fn set_index_buffer(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        buffer: Arc<wgpu::Buffer>,
        format: wgpu::IndexFormat,
    ) {
        if self.index.as_ref().is_some_and(|(old, kind)| *kind == format && Arc::ptr_eq(old, &buffer)) {
            return;
        }
        render_pass.set_index_buffer(buffer.slice(..), format);
        self.index = Some((buffer, format));
    }

    fn retain_buffer(&mut self, buffer: Arc<wgpu::Buffer>) {
        self.buffers.push(buffer);
    }

    fn set_bind_group_with_offsets(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        slot: u32,
        bind_group: Arc<wgpu::BindGroup>,
        offsets: &[u32],
    ) {
        if self.command_state.group_needs_set(slot, &bind_group, offsets) {
            render_pass.set_bind_group(slot, bind_group.as_ref(), offsets);
        }
    }

    fn set_bind_group(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        slot: u32,
        bind_group: Arc<wgpu::BindGroup>,
    ) {
        self.set_bind_group_with_offsets(render_pass, slot, bind_group, &[]);
    }

    fn set_pipeline(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        pipeline: Arc<wgpu::RenderPipeline>,
    ) {
        if self.command_state.pipeline_needs_set(&pipeline) {
            render_pass.set_pipeline(pipeline.as_ref());
        }
    }
}

struct ProjectedShroudTextureGroup {
    pipeline: Arc<wgpu::RenderPipeline>,
    bind_group: Arc<wgpu::BindGroup>,
}

pub struct MeshRenderManager {
    gpu_device: Arc<GpuDevice>,
    pub renderer_3d: Option<Arc<crate::process_state::Renderer3dRuntime>>,
    // Weak owners pin allocation identity, not model lifetime. Preparations
    // retire at the next frame boundary after the last mesh releases its model.
    preparedmodels: HashMap<usize, (std::sync::Weak<MeshModelClass>, Arc<PreparedMeshModel>)>,
    /// Lazily uploaded GPU views for pass textures that carry CPU-only
    /// pixels. C++ parity: WW3DAssetManager::Get_Texture creates the D3D
    /// texture on first use (W3DAssetManager.cpp:127-225); the port's pass
    /// textures are built with pixel data but no GPU upload, so the mesh
    /// manager owns the first-bind upload, keyed by texture name.
    gpu_texture_views: HashMap<String, Arc<wgpu::TextureView>>,
    // Actual texture instances can share a name but contain different pixels.
    // Weak ownership prevents the cache from extending their game-world lifetime.
    owned_texture_views: HashMap<usize, (std::sync::Weak<TextureClass>, Arc<wgpu::TextureView>)>,
    stats: MeshRenderStats,
    pipeline_mgr: WgpuPipelineManager,
    pass_texture_provider: Option<MeshPassTextureProvider>,
    color_format: wgpu::TextureFormat,
    depth_format: Option<wgpu::TextureFormat>,
    fallback_textures: MeshFallbackTextures,
    default_sampler: Arc<wgpu::Sampler>,
    mesh_filter: crate::config::RendererConfig,
    empty_vertex_color_buffer: Arc<wgpu::Buffer>,
    empty_illumination_buffer: Arc<wgpu::Buffer>,
    decal_queue: Vec<Arc<MeshClass>>,
    fvf_containers: Vec<Arc<DX8FVFCategoryContainer>>,
    live_csm: crate::rendering::shadow_system::live_cascade_shadow::LiveCascadeShadowMap,
    /// Shared model bind groups keyed by pipeline + arena pages (R5).
    model_groups: crate::rendering::wgpu_renderer::wgpu_material_binds::ModelGroupCache,
    /// Shared skinned group-2 (whole-page bones storage + dynamic UV uniform) bind groups (R5).
    skinned_groups: crate::rendering::wgpu_renderer::wgpu_material_binds::ModelGroupCache,
    /// Persistent GPU animation library shared by every skinned instance.
    pub(crate) animation_library: super::GpuAnimationLibrary,
    /// GPU frustum culling + indirect draw system (persistent grow-only buffers).
    pub(crate) indirect: super::GpuIndirectDrawSystem,
    /// Cached indirect group-2 bind groups keyed by pipeline/arena page and
    /// the persistent visible/anim buffers (zero per-frame creation once warm).
    indirect_groups: crate::rendering::wgpu_renderer::wgpu_material_binds::ModelGroupCache,
    /// This frame's indirect plan, built before the scene pass opens.
    indirect_plan: Option<super::IndirectFramePlan>,
    /// Permanent two-mat4 identity storage bound as `instances` for rigid
    /// draws that are not instanced, keeping bind groups cacheable.
    rigid_dummy_instances: Option<Arc<wgpu::Buffer>>,
    /// Shared dynamic-offset Camera / rigid UV bind groups keyed by pipeline + slot + page (R5).
    dynamic_uniform_groups:
        crate::rendering::wgpu_renderer::wgpu_material_binds::SingleDynamicGroupCache,
    /// Stencil shadow volumes for SHADOW_VOLUME casters (created on first use).
    shadow_volumes: Option<super::shadow_volume::ShadowVolumeRenderer>,
    /// Enhanced soft-edge resolve of the shadow stencil (created on first use).
    soft_shadows: Option<super::soft_shadow::SoftShadowResolve>,
    /// Optional map-authored ARGB shadow color (`WorldHeightMap.cpp:822-827`).
    shadow_color_argb: Option<u32>,
    /// Silhouette quads drawn by the last shadow pass (frame stats).
    last_shadow_volume_quads: u32,

    /// Frozen presentation texture installed for the current frame. The
    /// dedicated rigid/skinned draw pipeline is intentionally separate work;
    /// retaining it here closes the resource-ownership ingress without a live
    /// simulation query or scalar substitute.
    projected_shroud: Option<crate::rendering::projected_shroud::FrozenProjectedShroudTexture>,
    /// Group 3 binds only the installed sampler/view. Rigid and skinned
    /// pipelines each have a private layout even when sharing those inputs.
    projected_shroud_texture_groups: [Option<ProjectedShroudTextureGroup>; 2],

    /// Warn-once dedup for missing-texture binds, keyed by
    /// (lowercased texture name, reason). Mirrors C++ WW3D's single
    /// "texture not found" debug spam guard; prevents per-frame log floods.
    fallback_bind_warnings: HashMap<(String, &'static str), ()>,

    /// Reusable lowercase scratch buffer for texture-name lookups (zero heap alloc per draw).
    texture_lookup_key: String,

    /// Bind groups and static vertex-color buffers reused across draws (R5).
    bind_cache: super::bind_cache::MeshBindCache,

    /// This renderer's sorted-translucency queue (C++ `SortingRendererClass`).
    /// Owned per instance: flushing it can only draw this renderer's triangles.
    sorting: ww3d_gpu::SortingRenderer,
}

impl MeshRenderManager {
    pub fn new(gpu_device: Arc<GpuDevice>) -> Self {
        let pipeline_mgr = WgpuPipelineManager::new(gpu_device.clone());
        let device = gpu_device.wgpu_device();
        let queue = gpu_device.queue();
        let fallback_textures = Self::create_fallback_textures(device, queue);
        let default_sampler = Arc::new(device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("MeshManager Default Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        }));

        let empty_vertex_color_buffer = Arc::new(device.create_buffer_init(
            &wgpu::util::BufferInitDescriptor {
                label: Some("MeshManager Empty Vertex Color Buffer"),
                contents: bytemuck::cast_slice(&[0.0f32; 4]),
                usage: wgpu::BufferUsages::STORAGE,
            },
        ));
        let empty_illumination_buffer = Arc::new(device.create_buffer_init(
            &wgpu::util::BufferInitDescriptor {
                label: Some("MeshManager Empty Illumination Buffer"),
                contents: bytemuck::cast_slice(&[0.0f32; 4]),
                usage: wgpu::BufferUsages::STORAGE,
            },
        ));
        let live_csm =
            crate::rendering::shadow_system::live_cascade_shadow::LiveCascadeShadowMap::new(device);

        Self {
            renderer_3d: None,
            gpu_device,
            preparedmodels: HashMap::new(),
            gpu_texture_views: HashMap::new(),
            owned_texture_views: HashMap::new(),
            fallback_bind_warnings: HashMap::new(),
            texture_lookup_key: String::new(),
            bind_cache: super::bind_cache::MeshBindCache::default(),
            sorting: ww3d_gpu::SortingRenderer::new(),
            stats: MeshRenderStats::default(),
            pipeline_mgr,
            pass_texture_provider: None,
            color_format: wgpu::TextureFormat::Bgra8Unorm,
            depth_format: Some(ww3d_gpu::SCENE_DEPTH_FORMAT),
            fallback_textures,
            default_sampler,
            mesh_filter: crate::config::RendererConfig::default(),
            empty_vertex_color_buffer,
            empty_illumination_buffer,
            decal_queue: Vec::new(),
            fvf_containers: Vec::new(),
            animation_library: super::GpuAnimationLibrary::new(),
            indirect: super::GpuIndirectDrawSystem::new(),
            indirect_groups: Default::default(),
            indirect_plan: None,
            rigid_dummy_instances: None,
            live_csm,
            model_groups: Default::default(),
            skinned_groups: Default::default(),
            dynamic_uniform_groups: Default::default(),
            shadow_volumes: None,
            soft_shadows: None,
            shadow_color_argb: None,
            last_shadow_volume_quads: 0,

            projected_shroud: None,
            projected_shroud_texture_groups: [None, None],
        }
    }

    /// Set the map-authored ARGB shadow color (`WorldHeightMap.cpp:822-827` ->
    /// `TheW3DShadowManager->setShadowColor`).
    pub fn set_shadow_color_argb(&mut self, argb: u32) {
        self.shadow_color_argb = Some(argb);
        if let Some(volumes) = self.shadow_volumes.as_mut() {
            volumes.set_shadow_color_argb(argb);
        }
    }

    pub fn set_projected_shroud(
        &mut self,
        projected_shroud: Option<crate::rendering::projected_shroud::FrozenProjectedShroudTexture>,
    ) {
        let same_resources = self
            .projected_shroud
            .as_ref()
            .zip(projected_shroud.as_ref())
            .is_some_and(|(current, next)| {
                Arc::ptr_eq(current.texture_view(), next.texture_view())
                    && Arc::ptr_eq(current.sampler(), next.sampler())
            });
        if !same_resources {
            self.projected_shroud_texture_groups = [None, None];
        }
        self.projected_shroud = projected_shroud;
    }

    #[inline]
    pub fn projected_shroud_projection(
        &self,
    ) -> Option<crate::rendering::projected_shroud::ProjectedShroudProjection> {
        self.projected_shroud
            .as_ref()
            .map(|binding| binding.projection())
    }

    pub fn ensure_model(&mut self, model: &Arc<MeshModelClass>) -> W3dResult<()> {
        self.prepare_model(model).map(|_| ())
    }

    fn prepare_model(&mut self, model: &Arc<MeshModelClass>) -> W3dResult<Arc<PreparedMeshModel>> {
        self.preparemodel(model)
    }

    /// Install the host's archive-backed pass-texture resolver (C++
    /// `WW3DAssetManager::Get_Texture` parity). Called once at renderer
    /// initialization; the mesh manager consults it only for W3D pass
    /// textures that carry a name but no pixels.
    pub fn set_pass_texture_provider(&mut self, provider: MeshPassTextureProvider) {
        self.pass_texture_provider = Some(provider);
    }

    fn create_fallback_textures(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> MeshFallbackTextures {
        // Magenta missing texture — C++ MissingTexture::_Init binds 0x7FFF00FF
        // (missingtexture.cpp:74) and dx8wrapper.cpp:2875-2889 hands that
        // surface back on a true archive miss. Binding white here is what
        // painted every unresolved unit texture white; Main's ForwardPass
        // fallback (forward_materials.rs) uses the same magenta pixel.
        let white_pixel: [u8; 4] = MISSING_TEXTURE_PIXEL;

        let texture_2d = Arc::new(device.create_texture(&TextureDescriptor {
            label: Some("MeshManager Fallback Texture 2D"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        }));
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: texture_2d.as_ref(),
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &white_pixel,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let view_2d = Arc::new(texture_2d.create_view(&TextureViewDescriptor::default()));

        let texture_cube = Arc::new(device.create_texture(&TextureDescriptor {
            label: Some("MeshManager Fallback Texture Cube"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        }));

        for layer in 0..6 {
            queue.write_texture(
                TexelCopyTextureInfo {
                    texture: texture_cube.as_ref(),
                    mip_level: 0,
                    origin: Origin3d {
                        x: 0,
                        y: 0,
                        z: layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &white_pixel,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
        }

        let view_cube = Arc::new(texture_cube.create_view(&TextureViewDescriptor {
            label: Some("MeshManager Fallback Cube View"),
            dimension: Some(TextureViewDimension::Cube),
            ..Default::default()
        }));

        MeshFallbackTextures {
            _texture_2d: texture_2d,
            view_2d,
            _texture_cube: texture_cube,
            view_cube,
        }
    }

    pub fn ensuremodel(&mut self, model: &Arc<MeshModelClass>) -> W3dResult<()> {
        self.preparemodel(model).map(|_| ())
    }

    fn preparemodel(&mut self, model: &Arc<MeshModelClass>) -> W3dResult<Arc<PreparedMeshModel>> {
        let key = Arc::as_ptr(model) as usize;
        let current_revision = model.revision();
        if let Some((owner, prepared)) = self.preparedmodels.get(&key) {
            if std::sync::Weak::ptr_eq(owner, &Arc::downgrade(model))
                && prepared.source_revision == current_revision
            {
                return Ok(Arc::clone(prepared));
            }
        }

        let prepared = Arc::new(PreparedMeshModel::frommodel(
            self.gpu_device.wgpu_device(),
            model.as_ref(),
        )?);
        self.preparedmodels
            .insert(key, (Arc::downgrade(model), Arc::clone(&prepared)));
        Ok(prepared)
    }

    /// Start a frame after previous submissions have released their meshes.
    /// Retire dead models' CPU geometry, materials and GPU buffers, matching
    /// MeshModelClass::~MeshModelClass → Unregister_Mesh_Type in C++
    /// (meshmdl.cpp:68-74, dx8renderer.cpp:1997-2008). Keep live preparations,
    /// including models not submitted this frame. Arena-backed groups die with
    /// their pages and idle persistent groups age out independently.
    pub fn begin_frame_caches(&mut self) {
        // Read once per frame. The same shared texture can be used by renderers
        // with different filter settings.
        if let Some(runtime) = self.renderer_3d.as_deref() {
            self.mesh_filter = crate::config::get(runtime);
        }
        self.preparedmodels
            .retain(|_, (owner, _)| owner.strong_count() != 0);
        self.model_groups.retain(|_, group| group.pages_alive());
        self.skinned_groups.retain(|_, group| group.pages_alive());
        self.indirect_groups.retain(|_, group| group.pages_alive());
        self.dynamic_uniform_groups
            .retain(|_, group| group.page_alive());
        self.bind_cache.begin_frame();
        self.bind_cache.begin_pass();
        self.sorting.begin_frame();
        let gpu = Arc::clone(&self.gpu_device);
        let _ = self.animation_library.ensure_gpu_buffer(&gpu);
    }

    pub fn lookup_gpu_anim_clip(&self, key: u64) -> Option<super::GpuAnimClipHandle> {
        self.animation_library.lookup(key)
    }

    pub fn register_gpu_anim_clip(
        &mut self,
        key: u64,
        bone_count: u16,
        num_frames: u32,
        matrices: &[Mat4],
    ) -> super::GpuAnimClipHandle {
        self.animation_library.register(key, bone_count, num_frames, matrices)
    }

    pub fn gpu_anim_clip_count(&self) -> usize {
        self.animation_library.clip_count()
    }

    /// Bind-group cache hits/misses since the last [`Self::begin_frame_caches`].
    pub fn bind_cache_stats(&self) -> super::bind_cache::MeshBindCacheStats {
        self.bind_cache.stats
    }

    /// Number of sorted draws queued since the last [`Self::flush_sorted`].
    pub fn sorted_batch_count(&self) -> usize {
        self.sorting.node_count()
    }

    /// Draw this renderer's sorted triangles back to front into `pass`
    /// (C++ `SortingRendererClass::Flush`), then clear them.
    pub fn flush_sorted(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        let gpu = Arc::clone(&self.gpu_device);
        self.sorting.flush(gpu.wgpu_device(), gpu.queue(), pass);
    }

    /// Drop queued sorted batches without drawing (frame abandoned).
    pub fn discard_sorted(&mut self) {
        self.sorting.clear();
    }

    pub fn get_stats(&self) -> &MeshRenderStats {
        &self.stats
    }

    pub fn reset_stats(&mut self) {
        self.stats = MeshRenderStats::default();
    }

    pub fn set_render_formats(
        &mut self,
        color_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
    ) {
        self.color_format = color_format;
        self.depth_format = depth_format;
    }

    pub fn render_pass(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        opaque_meshes: &[Arc<MeshClass>],
        blended_meshes: &[Arc<MeshClass>],
        render_info: &RenderInfoClass,
        arena: &mut FrameUniformArena,
    ) -> W3dResult<()> {
        self.render_pass_with_shadow_volumes(
            render_pass,
            opaque_meshes,
            &[],
            blended_meshes,
            render_info,
            arena,
        )
    }

    /// Opaque meshes, then the stencil shadow volumes of `shadow_casters`
    /// (C++ `DoShadows` stencil slot), then blended meshes. The pass's depth
    /// attachment must carry a stencil aspect cleared to zero when casters
    /// are given.
    pub fn render_pass_with_shadow_volumes(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        opaque_meshes: &[Arc<MeshClass>],
        shadow_casters: &[Arc<MeshClass>],
        blended_meshes: &[Arc<MeshClass>],
        render_info: &RenderInfoClass,
        arena: &mut FrameUniformArena,
    ) -> W3dResult<()> {
        let mut pass_resources = RenderPassResources::default();
        self.last_shadow_volume_quads = 0;
        let result = (|| {
            self.render_skin_runs(opaque_meshes, false, render_info, render_pass, arena, &mut pass_resources)?;
            if !shadow_casters.is_empty() && self.stencil_available() {
                self.record_shadow_volumes(render_pass, shadow_casters, render_info);
                // This pass writes pipeline and group state directly, outside
                // RenderPassResources' tracked setters.
                pass_resources.invalidate_command_state();
            }
            self.render_skin_runs(blended_meshes, true, render_info, render_pass, arena, &mut pass_resources)?;
            Ok(())
        })();
        // The pass's uniforms are staged in the arena; queue them (one write
        // per page) before anyone can submit the recorded pass.
        arena.flush(self.gpu_device.as_ref());
        result
    }

    /// Enhanced first half of [`Self::render_pass_with_shadow_volumes`]:
    /// opaque meshes and the volume stencil counts, without the hard fill.
    /// Returns whether volumes were drawn; the caller then closes the pass,
    /// calls [`Self::resolve_soft_shadow_mask`], reopens the scene pass,
    /// calls [`Self::composite_soft_shadow`] and [`Self::render_blended_meshes`].
    pub fn render_opaque_and_shadow_stencil(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        opaque_meshes: &[Arc<MeshClass>],
        shadow_casters: &[Arc<MeshClass>],
        render_info: &RenderInfoClass,
        arena: &mut FrameUniformArena,
    ) -> W3dResult<bool> {
        let mut pass_resources = RenderPassResources::default();
        self.last_shadow_volume_quads = 0;
        let result = (|| {
            self.render_skin_runs(opaque_meshes, false, render_info, render_pass, arena, &mut pass_resources)?;
            let mut drawn = false;
            if !shadow_casters.is_empty() && self.stencil_available() {
                drawn = self
                    .record_shadow_volume_stencil(render_pass, shadow_casters, render_info, true)
                    .is_some();
            }
            Ok(drawn)
        })();
        arena.flush(self.gpu_device.as_ref());
        result
    }

    /// Resolve this frame's shadow stencil into the blurred soft mask. Records
    /// on `encoder` (the scene pass must be closed); `depth` is the scene
    /// depth/stencil attachment.
    pub fn resolve_soft_shadow_mask(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        depth: &wgpu::TextureView,
        timing: &mut ww3d_gpu::scene_pass::ScenePass,
    ) {
        let (Some(depth_format), Some(volumes)) = (self.depth_format, self.shadow_volumes.as_ref())
        else {
            return;
        };
        let shadow_color = volumes.shadow_color();
        let device = self.gpu_device.wgpu_device();
        let color_format = self.color_format;
        self.soft_shadows
            .get_or_insert_with(|| {
                super::soft_shadow::SoftShadowResolve::new(device, color_format, depth_format)
            })
            .record_mask(device, self.gpu_device.queue(), encoder, depth, shadow_color, timing);
    }

    /// Multiply the soft mask into the reopened scene pass.
    pub fn composite_soft_shadow(&self, render_pass: &mut wgpu::RenderPass<'_>) {
        if let Some(soft) = self.soft_shadows.as_ref() {
            soft.composite(render_pass);
        }
    }

    /// Second half of the Enhanced split: the blended meshes.
    pub fn render_blended_meshes(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        blended_meshes: &[Arc<MeshClass>],
        render_info: &RenderInfoClass,
        arena: &mut FrameUniformArena,
    ) -> W3dResult<()> {
        let mut pass_resources = RenderPassResources::default();
        let result = (|| {
            self.render_skin_runs(blended_meshes, true, render_info, render_pass, arena, &mut pass_resources)?;
            Ok(())
        })();
        arena.flush(self.gpu_device.as_ref());
        result
    }

    /// Whether the scene depth format has the stencil the shadow pass needs.
    pub fn stencil_available(&self) -> bool {
        self.depth_format
            .is_some_and(|format| format.has_stencil_aspect())
    }

    /// Silhouette quads drawn by the last shadow pass.
    pub fn last_shadow_volume_quads(&self) -> u32 {
        self.last_shadow_volume_quads
    }

    fn record_shadow_volumes(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        casters: &[Arc<MeshClass>],
        render_info: &RenderInfoClass,
    ) {
        self.record_shadow_volume_stencil(render_pass, casters, render_info, false);
    }

    /// Record the volumes; `stencil_only` skips the hard fill.
    fn record_shadow_volume_stencil(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        casters: &[Arc<MeshClass>],
        render_info: &RenderInfoClass,
        stencil_only: bool,
    ) -> Option<u32> {
        let depth_format = self.depth_format?;
        let device = self.gpu_device.wgpu_device();
        let color_format = self.color_format;
        let shadow_color = self.shadow_color_argb;
        let volumes = self.shadow_volumes.get_or_insert_with(|| {
            let mut renderer =
                super::shadow_volume::ShadowVolumeRenderer::new(device, color_format, depth_format);
            if let Some(argb) = shadow_color {
                renderer.set_shadow_color_argb(argb);
            }
            renderer
        });
        let (queue, view_proj) =
            (self.gpu_device.queue(), render_info.camera.get_cached_view_projection_matrix());
        let light = sun_direction(render_info);
        let drawn = if stencil_only {
            volumes.record_stencil(device, queue, render_pass, casters, view_proj, light)
        } else {
            Some(volumes.record(device, queue, render_pass, casters, view_proj, light))
        };
        self.last_shadow_volume_quads = drawn.unwrap_or(0);
        drawn
    }

    /// Select the lighting environment owned by this MeshClass when one has
    /// been frozen by its source Drawable.  The ordinary scene environment
    /// remains the fallback.  C++ allows a render object to carry a distinct
    /// environment (the W3D ghost branch uses its always-fogged environment),
    /// so dropping this field at the WGPU boundary would make such objects
    /// indistinguishable from normal geometry.
    fn render_info_for_mesh<'a>(
        mesh: &MeshClass,
        render_info: &'a RenderInfoClass,
    ) -> Cow<'a, RenderInfoClass> {
        if let Some(environment) = mesh.get_lighting_environment() {
            let mut selected = render_info.clone();
            selected.set_lighting_environment((**environment).clone());
            Cow::Owned(selected)
        } else {
            Cow::Borrowed(render_info)
        }
    }

    pub(crate) fn record_occlusion_meshes<'mesh>(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        meshes: impl IntoIterator<Item = &'mesh Arc<MeshClass>>,
        render_info: &RenderInfoClass,
        arena: &mut FrameUniformArena,
        layer: OcclusionMaskLayer,
    ) -> W3dResult<()> {
        let mut resources = RenderPassResources::default();
        render_pass.set_stencil_reference(layer.reference());
        for mesh in meshes {
            self.render_mesh_with_occlusion(
                mesh, render_info, render_pass, arena, &mut resources, Some(layer),
            )?;
        }
        Ok(())
    }

    // Blend order is already established. Only combine consecutive skins
    // of the same opaque material or its depth-read-only fading variant.
    /// Permanent identity two-mat4 storage bound as `instances` for rigid
    /// draws that are not instanced, so bind groups stay cached per page.
    pub(crate) fn rigid_dummy_instances(&mut self) -> Arc<wgpu::Buffer> {
        if self.rigid_dummy_instances.is_none() {
            let identity = [Mat4::IDENTITY, Mat4::IDENTITY];
            self.rigid_dummy_instances = Some(Arc::new(
                self.gpu_device.wgpu_device().create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("Rigid dummy instances"),
                        contents: bytemuck::cast_slice(&identity),
                        usage: wgpu::BufferUsages::STORAGE,
                    },
                ),
            ));
        }
        Arc::clone(self.rigid_dummy_instances.as_ref().unwrap())
    }

    /// True when a rigid mesh can join an instanced indirect opaque batch:
    /// single opaque material pass, indexed geometry, no per-instance
    /// material state the batch cannot carry.
    fn rigid_indirect_eligible(
        &self,
        mesh: &MeshClass,
        model: &Arc<crate::rendering::mesh_system::MeshModelClass>,
        first: &MeshClass,
    ) -> bool {
        if mesh.is_decal_instance
            || mesh.presentation_opacity() < 0.999
            || mesh.construction_front.is_some()
            || mesh.uv_offset_override().is_some()
            || (mesh.projected_shroud_eligible() && self.projected_shroud.is_some())
            || !mesh.model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model))
            || mesh.get_sort_level() != first.get_sort_level()
            || mesh.frozen_fow_visibility().model_uniform_values()
                != first.frozen_fow_visibility().model_uniform_values()
        {
            return false;
        }
        match (first.get_lighting_environment(), mesh.get_lighting_environment()) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b)
                || crate::rendering::wgpu_renderer::wgpu_material_binds::same_draw_lighting(a, b),
            _ => false,
        }
    }

    /// Plan this frame's indirect batches over the ordered opaque mesh list,
    /// upload inputs/args/frustum planes, and record the culling compute pass
    /// into `encoder` (which runs before any scene pass opens). Both skinned
    /// GPU-animation-library runs and rigid single-pass opaque runs coalesce;
    /// every other mesh falls back to the direct path untouched.
    pub fn prepare_indirect_frame(
        &mut self,
        opaque: &[Arc<MeshClass>],
        view_proj: &Mat4,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        self.indirect_plan = None;
        if std::env::var_os("GENERALS_NO_INDIRECT").is_some() {
            return;
        }
        let mut plan = super::IndirectFramePlan::default();
        let mut out_base = 0u32;
        let mut i = 0usize;
        while i < opaque.len() {
            let first = opaque[i].as_ref();
            let mut run = 0usize;
            let mut skinned = false;
            let mut bone_count = 0u16;
            let mut batch_prepared: Option<Arc<PreparedMeshModel>> = None;
            let Some(model) = first.model.as_ref() else {
                i += 1;
                continue;
            };
            let is_sorting = self.renderer_3d.as_ref().is_some_and(|r|
                DX8FVFCategoryContainer::sorting_for_mesh(r, model.flags, first.get_sort_level()));
            if !is_sorting && opaque.len() - i > 1 {
                if model.is_skinned()
                    && first.bone_palette.is_empty()
                    && let Some(first_pose) = first.gpu_anim_pose()
                {
                    // Mirror the stride-2 run detection in render_skin_runs.
                    let model = Arc::clone(model);
                    let lib_compatible = |mesh: &MeshClass| {
                        !mesh.is_decal_instance && mesh.presentation_opacity() >= 0.999
                            && mesh.construction_front.is_none() && mesh.uv_offset_override().is_none()
                            && !(mesh.projected_shroud_eligible() && self.projected_shroud.is_some())
                            && mesh.model.as_ref().is_some_and(|m| Arc::ptr_eq(m, &model))
                            && mesh.get_sort_level() == first.get_sort_level()
                            && mesh.frozen_fow_visibility().model_uniform_values()
                                == first.frozen_fow_visibility().model_uniform_values()
                            && mesh.bone_palette.is_empty()
                            && mesh.gpu_anim_pose().is_some_and(|pose| pose.bone_count == first_pose.bone_count)
                            && match (first.get_lighting_environment(), mesh.get_lighting_environment()) {
                                (None, None) => true,
                                (Some(a), Some(b)) => Arc::ptr_eq(a, b)
                                    || crate::rendering::wgpu_renderer::wgpu_material_binds::same_draw_lighting(a, b),
                                _ => false,
                            }
                    };
                    let count = opaque[i..].iter().take(1024)
                        .take_while(|mesh| lib_compatible(mesh)).count();
                    if count > 1 {
                        if let Ok(prepared) = self.preparemodel(&model) {
                            if prepared.material_passes.len() == 1
                                && prepared.material_passes[0].shader.blend_mode() == MaterialBlendMode::Opaque
                                && prepared.is_skinned
                                && prepared.index_buffer.is_some()
                                && !prepared.pass_index_ranges.is_empty()
                            {
                                run = count;
                                skinned = true;
                                bone_count = first_pose.bone_count;
                                batch_prepared = Some(prepared);
                            }
                        }
                    }
                } else if !model.is_skinned() {
                    let model = Arc::clone(model);
                    let count = opaque[i..].iter().take(1024)
                        .take_while(|mesh| self.rigid_indirect_eligible(mesh, &model, first)).count();
                    if count > 1 {
                        if let Ok(prepared) = self.preparemodel(&model) {
                            if prepared.material_passes.len() == 1
                                && prepared.material_passes[0].shader.blend_mode() == MaterialBlendMode::Opaque
                                && !prepared.is_skinned
                                && prepared.index_buffer.is_some()
                                && prepared.rounded_stone.is_none()
                                && !prepared.pass_index_ranges.is_empty()
                            {
                                run = count;
                                batch_prepared = Some(prepared);
                            }
                        }
                    }
                }
            }
            if run == 0 {
                i += 1;
                continue;
            }
            let Some(prepared) = batch_prepared else {
                i += 1;
                continue;
            };
            let batch_index = plan.args.len() as u32;
            let (first_index, index_count) = prepared.pass_index_ranges[0];
            plan.args.push(super::DrawIndexedIndirectArgs {
                index_count,
                instance_count: 0,
                first_index,
                base_vertex: 0,
                first_instance: 0,
            });
            let indirect_byte_offset = batch_index as u64
                * std::mem::size_of::<super::DrawIndexedIndirectArgs>() as u64;
            for mesh in &opaque[i..i + run] {
                let (normal, sphere) = if skinned {
                    let pose = mesh.gpu_anim_pose().expect("planned skinned batch has a pose");
                    let mut normal = mesh.transform.inverse().transpose();
                    normal.x_axis.w = mesh.presentation_opacity();
                    normal.y_axis.w = f32::from_bits(pose.pose_a_base);
                    normal.z_axis.w = f32::from_bits(pose.pose_b_base);
                    normal.w_axis.w = pose.blend_t;
                    (normal, prepared.local_sphere)
                } else {
                    let mut normal = mesh.transform.inverse().transpose();
                    normal.x_axis.w = mesh.presentation_opacity();
                    (normal, prepared.local_sphere)
                };
                plan.inputs.push(super::GpuInstanceInput {
                    world: mesh.transform.to_cols_array_2d(),
                    normal_and_anim: normal.to_cols_array_2d(),
                    local_sphere: sphere,
                    batch_meta: [batch_index, out_base, 0, 0],
                });
            }
            plan.by_first_mesh.insert(
                Arc::as_ptr(&opaque[i]) as usize,
                super::IndirectBatchDraw {
                    indirect_byte_offset,
                    out_base_mat4: out_base,
                    input_count: run as u32,
                    skinned,
                    bone_count,
                },
            );
            out_base += 2 * run as u32;
            i += run;
        }
        if plan.inputs.is_empty() {
            return;
        }
        let planes = super::extract_frustum_planes(view_proj);
        let gpu = self.gpu_device.clone();
        self.indirect.record_cull_pass(
            gpu.as_ref(),
            encoder,
            &plan.inputs,
            &plan.args,
            &planes,
        );
        self.indirect_plan = Some(plan);
    }

    /// Access the planned batch starting at `mesh`, if any.
    pub(crate) fn indirect_batch_for(&self, mesh: &Arc<MeshClass>) -> Option<super::IndirectBatchDraw> {
        self.indirect_plan
            .as_ref()
            .and_then(|plan| plan.by_first_mesh.get(&(Arc::as_ptr(mesh) as usize)).copied())
    }

    /// Discard the frame's indirect plan (end of the mesh flush).
    pub fn clear_indirect_plan(&mut self) {
        self.indirect_plan = None;
    }

    fn render_skin_runs(
        &mut self,
        mut meshes: &[Arc<MeshClass>],
        fading: bool,
        info: &RenderInfoClass,
        pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<()> {
        // Keep an unbatched reference path for dev GPU comparisons.
        let enabled = !cfg!(debug_assertions) || std::env::var_os("GENERALS_NO_SKIN_BATCH").is_none();
        while let Some(first) = meshes.first() {
            let mut count = 1;
            // GPU-culled indirect batches planned before the scene pass opened
            // take precedence: one draw_indexed_indirect replaces the whole run.
            if !fading && info.additional_material_passes.is_empty()
                && let Some(batch) = self.indirect_batch_for(first)
                && (batch.input_count as usize) <= meshes.len()
            {
                count = batch.input_count as usize;
                resources.skin_count = batch.input_count;
                resources.indirect_batch = Some(batch);
                self.stats.meshes_rendered += (count - 1) as u32;
                self.render_mesh(first, info, pass, arena, resources)?;
                resources.indirect_batch = None;
                resources.skin_records.clear();
                resources.skin_stride = 0;
                resources.skin_count = 0;
                resources.skin_palette_len = 0;
                meshes = &meshes[count..];
                continue;
            }
            if enabled && meshes.len() > 1 && info.additional_material_passes.is_empty()
                && let Some(model) = first.model.as_ref()
                && model.is_skinned()
                && meshes[1].model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model))
                && !self.renderer_3d.as_ref().is_some_and(|r|
                    DX8FVFCategoryContainer::sorting_for_mesh(r, model.flags, first.get_sort_level()))
            {
                let stride = first.bone_palette.len() + 2;
                // GPU animation library runs: instances share the mesh and
                // skeleton but may play different clips and frames. They only
                // carry 2 header matrices each, so the batch cap is 1024.
                if first.bone_palette.is_empty()
                    && let Some(first_pose) = first.gpu_anim_pose()
                {
                    let lib_compatible = |mesh: &MeshClass| {
                        !mesh.is_decal_instance && (mesh.presentation_opacity() < 0.999) == fading
                            && mesh.construction_front.is_none() && mesh.uv_offset_override().is_none()
                            && !(mesh.projected_shroud_eligible() && self.projected_shroud.is_some())
                            && mesh.model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model))
                            && mesh.get_sort_level() == first.get_sort_level()
                            && mesh.frozen_fow_visibility().model_uniform_values()
                                == first.frozen_fow_visibility().model_uniform_values()
                            && mesh.bone_palette.is_empty()
                            && mesh.gpu_anim_pose().is_some_and(|pose| pose.bone_count == first_pose.bone_count)
                            && match (first.get_lighting_environment(), mesh.get_lighting_environment()) {
                                (None, None) => true,
                                (Some(a), Some(b)) => Arc::ptr_eq(a, b)
                                    || crate::rendering::wgpu_renderer::wgpu_material_binds::same_draw_lighting(a, b),
                                _ => false,
                            }
                    };
                    let run = meshes.iter().take(1024)
                        .take_while(|mesh| lib_compatible(mesh)).count();
                    if run > 1 {
                        let prepared = self.preparemodel(model)?;
                        if let [material] = prepared.material_passes.as_slice()
                            && material.shader.blend_mode() == MaterialBlendMode::Opaque
                            && prepared.is_skinned
                        {
                            count = run;
                            resources.skin_stride = 2;
                            resources.skin_count = count as u32;
                            resources.skin_palette_len = u32::from(first_pose.bone_count);
                            super::pack_gpu_lib_skin_instances(&meshes[..count], &mut resources.skin_records);
                            self.stats.meshes_rendered += (count - 1) as u32;
                        }
                    }
                } else if (1..=256).contains(&first.bone_palette.len()) {
                let compatible = |mesh: &MeshClass| {
                    !mesh.is_decal_instance && (mesh.presentation_opacity() < 0.999) == fading
                        && mesh.construction_front.is_none() && mesh.uv_offset_override().is_none()
                        && !(mesh.projected_shroud_eligible() && self.projected_shroud.is_some())
                        && mesh.model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model))
                        && mesh.get_sort_level() == first.get_sort_level()
                        && mesh.frozen_fow_visibility().model_uniform_values()
                            == first.frozen_fow_visibility().model_uniform_values()
                        && mesh.bone_palette.len() + 2 == stride
                        && match (first.get_lighting_environment(), mesh.get_lighting_environment()) {
                            (None, None) => true,
                            (Some(a), Some(b)) => Arc::ptr_eq(a, b)
                                || crate::rendering::wgpu_renderer::wgpu_material_binds::same_draw_lighting(a, b),
                            _ => false,
                        }
                };
                // Cap scratch space and each arena allocation at 256 KiB.
                let run = meshes.iter().take((4096 / stride).min(128))
                    .take_while(|mesh| compatible(mesh)).count();
                if run > 1 {
                    let prepared = self.preparemodel(model)?;
                    if let [material] = prepared.material_passes.as_slice()
                        && material.shader.blend_mode() == MaterialBlendMode::Opaque
                        && prepared.is_skinned
                    {
                        count = run;
                        resources.skin_stride = stride as u32;
                        resources.skin_count = count as u32;
                        pack_skin_instances(&meshes[..count], &mut resources.skin_records);
                        self.stats.meshes_rendered += (count - 1) as u32;
                    }
                }
                }
            }
            self.render_mesh(first, info, pass, arena, resources)?;
            resources.skin_records.clear();
            resources.skin_stride = 0;
            resources.skin_count = 0;
            resources.skin_palette_len = 0;
            resources.indirect_batch = None;
            meshes = &meshes[count..];
        }
        Ok(())
    }

    fn render_mesh(
        &mut self,
        mesh: &Arc<MeshClass>,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<()> {
        self.render_mesh_with_occlusion(mesh, render_info, render_pass, arena, resources, None)
    }

    fn render_mesh_with_occlusion(
        &mut self,
        mesh: &Arc<MeshClass>,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
        occlusion_mask: Option<OcclusionMaskLayer>,
    ) -> W3dResult<()> {
        let Some(model) = mesh.model.as_ref() else {
            return Ok(());
        };
        self.stats.meshes_rendered += 1;

        let prepared = self.preparemodel(model)?;
        let prepared = if render_info.camera.surface_detail {
            prepared.rounded_stone.as_ref().unwrap_or(&prepared)
        } else {
            &prepared
        };
        let mesh_render_info = Self::render_info_for_mesh(mesh, render_info);
        let render_info = mesh_render_info.as_ref();

        resources.set_vertex_buffer(render_pass, 0, Arc::clone(&prepared.vertex_buffer));

        if let Some(index_buffer) = prepared.index_buffer.as_ref() {
            resources.set_index_buffer(
                render_pass,
                Arc::clone(index_buffer),
                wgpu::IndexFormat::Uint32,
            );
        }

        // Shared by every sorted material pass of this mesh instance.
        let mut sorted_skin_positions = None;

        for pass in &prepared.material_passes {
            self.draw_material_pass(
                mesh,
                &prepared,
                pass,
                render_info,
                render_pass,
                arena,
                resources,
                &mut sorted_skin_positions,
                occlusion_mask,
            )?;
        }

        for extra_pass in &render_info.additional_material_passes {
            self.draw_material_pass(
                mesh,
                &prepared,
                extra_pass,
                render_info,
                render_pass,
                arena,
                resources,
                &mut sorted_skin_positions,
                occlusion_mask,
            )?;
        }

        if occlusion_mask.is_some() {
            resources.clear();
            return Ok(());
        }

        // C++ W3DScene appends W3DShroudMaterialPass after the authored
        // material passes for a non-clear Drawable.  It is deliberately a
        // separate world-projected pass: authored material UVs must not be
        // reused for terrain shroud sampling.
        if mesh.projected_shroud_eligible() && self.projected_shroud.is_some() {
            self.draw_projected_shroud_pass(
                mesh,
                &prepared,
                render_info,
                render_pass,
                arena,
                resources,
            )?;
        }

        resources.clear();
        Ok(())
    }

    fn draw_projected_shroud_pass(
        &mut self,
        mesh: &MeshClass,
        prepared: &PreparedMeshModel,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<()> {
        let dummy_instances = self.rigid_dummy_instances();
        let Some(projected) = self.projected_shroud.as_ref() else {
            return Ok(());
        };

        let shader =
            crate::rendering::projected_shroud::ProjectedShroudMaterialPassContract::CXX.shader();
        let vertex_format = if prepared.is_skinned {
            VertexFormat::ProjectedShroudSkinned
        } else {
            VertexFormat::ProjectedShroudBasic
        };
        let pipeline = self.pipeline_mgr.get_or_create(
            &shader,
            0,
            prepared.is_skinned,
            false,
            false,
            wgpu::PrimitiveTopology::TriangleList,
            vertex_format,
            self.color_format,
            self.depth_format,
            0,
            false,
        );

        let camera_binds = match resources.camera_slice.as_ref() {
            Some(slice) => WgpuMaterialBinds::camera_dynamic_from_slice(
                self.gpu_device.as_ref(),
                pipeline.as_ref(),
                0,
                slice,
                &mut self.dynamic_uniform_groups,
            ),
            None => {
                let slice = WgpuMaterialBinds::allocate_camera_slice(
                    self.gpu_device.as_ref(),
                    arena,
                    render_info,
                )?;
                let binds = WgpuMaterialBinds::camera_dynamic_from_slice(
                    self.gpu_device.as_ref(),
                    pipeline.as_ref(),
                    0,
                    &slice,
                    &mut self.dynamic_uniform_groups,
                );
                resources.camera_slice = Some(slice);
                binds
            }
        };
        self.bind_cache.record_lookup(camera_binds.created);
        let projection = projected.projection();
        let model_binds = WgpuMaterialBinds::model(
            self.gpu_device.as_ref(),
            pipeline.as_ref(),
            1,
            &mesh.transform,
            render_info,
            0,
            0,
            0,
            0,
            0,
            None,
            [
                projection.uv_scale[0],
                projection.uv_scale[1],
                projection.uv_offset[0],
                projection.uv_offset[1],
            ],
            [0.0; 4],
            [0.0; 4],
            [
                projection.shroud_color[0],
                projection.shroud_color[1],
                projection.shroud_color[2],
                1.0,
            ],
            Vec3::ZERO,
            arena,
            Some(1.0),
            Some(1.0),
            Some(1.0),
            Some(&self.live_csm),
            &mut self.model_groups,
        )?;

        resources.set_pipeline(render_pass, Arc::clone(&pipeline));
        resources.retain_buffer(Arc::clone(&camera_binds.buffer));
        resources.set_bind_group_with_offsets(
            render_pass,
            0,
            Arc::clone(&camera_binds.bind_group),
            &[camera_binds.offset],
        );
        resources.retain_buffer(Arc::clone(&model_binds.model_buffer));
        resources.retain_buffer(Arc::clone(&model_binds.lighting_buffer));
        resources.set_bind_group_with_offsets(
            render_pass,
            1,
            Arc::clone(&model_binds.bind_group),
            &model_binds.offsets,
        );

        if prepared.is_skinned {
            let identity_palette = [Mat4::IDENTITY];
            let palette = mesh
                .bone_palette_view()
                .map(|view| view.matrices)
                .filter(|matrices| !matrices.is_empty())
                .unwrap_or(&identity_palette);
            let mut shroud_lib_records = [Mat4::IDENTITY; 2];
            let shroud_pose = if mesh.bone_palette.is_empty() {
                mesh.gpu_anim_pose()
            } else {
                None
            };
            if let Some(pose) = shroud_pose {
                let mut normal = mesh.transform.inverse().transpose();
                normal.x_axis.w = mesh.presentation_opacity();
                normal.y_axis.w = f32::from_bits(pose.pose_a_base);
                normal.z_axis.w = f32::from_bits(pose.pose_b_base);
                normal.w_axis.w = pose.blend_t;
                shroud_lib_records[0] = mesh.transform;
                shroud_lib_records[1] = normal;
            }
            let (bones, instance_stride, palette_len_override) = match shroud_pose {
                Some(pose) => (&shroud_lib_records[..], 2u32, Some(u32::from(pose.bone_count))),
                None => (palette, 0u32, None),
            };
            let gpu = Arc::clone(&self.gpu_device);
            let anim_library = self.animation_library.ensure_gpu_buffer(&gpu);
            let binds = WgpuMaterialBinds::skinned_group2(
                self.gpu_device.as_ref(),
                pipeline.as_ref(),
                2,
                bones,
                instance_stride,
                &anim_library,
                palette_len_override,
                None,
                render_info.time,
                arena,
                &mut self.skinned_groups,
            )?;
            resources.retain_buffer(Arc::clone(&binds.bones_buffer));
            resources.retain_buffer(Arc::clone(&binds.uv_transform_buffer));
            resources.set_bind_group_with_offsets(
                render_pass,
                2,
                Arc::clone(&binds.bind_group),
                &[binds.offset],
            );
        } else {
            // World-space shroud projection has no authored UV transform.
            // Retain one neutral uniform for this rigid pipeline layout.
            const PROJECTED_UV_GROUP: u32 = 2;
            let binds = WgpuMaterialBinds::uv_transform_dynamic(
                self.gpu_device.as_ref(),
                pipeline.as_ref(),
                PROJECTED_UV_GROUP,
                None,
                0.0,
                arena,
                &mut self.dynamic_uniform_groups,
                &mut resources.projected_uv,
                &dummy_instances,
            )?;
            #[cfg(test)]
            if binds.created {
                self.stats.projected_shroud_rigid_uv_binds_created += 1;
            }
            resources.retain_buffer(binds.buffer);
            resources.set_bind_group_with_offsets(
                render_pass,
                PROJECTED_UV_GROUP,
                binds.bind_group,
                &[binds.offset],
            );
        }

        let projected_kind = usize::from(prepared.is_skinned);
        let texture_group = &self.projected_shroud_texture_groups[projected_kind];
        let projected_group = match texture_group {
            Some(cached) if Arc::ptr_eq(&cached.pipeline, &pipeline) => Arc::clone(&cached.bind_group),
            _ => {
                let bind_group = self.create_projected_shroud_bind_group(pipeline.as_ref(), projected);
                #[cfg(test)]
                {
                    self.stats.projected_shroud_texture_binds_created += 1;
                }
                self.projected_shroud_texture_groups[projected_kind] =
                    Some(ProjectedShroudTextureGroup {
                        pipeline: Arc::clone(&pipeline),
                        bind_group: Arc::clone(&bind_group),
                    });
                bind_group
            }
        };
        resources.set_bind_group(render_pass, 3, projected_group);

        resources.set_vertex_buffer(render_pass, 0, Arc::clone(&prepared.vertex_buffer));
        if let Some(index_buffer) = prepared.index_buffer.as_ref() {
            resources.set_index_buffer(
                render_pass,
                Arc::clone(index_buffer),
                wgpu::IndexFormat::Uint32,
            );
        }

        // The additional shroud pass covers every authored material range,
        // while retaining each range's index selection and avoiding a second
        // draw of any geometry that the source model does not own.
        for pass in &prepared.material_passes {
            self.issue_draw_call(prepared, pass, render_pass, 1);
        }
        self.stats.material_passes += prepared.material_passes.len() as u32;
        self.stats.shader_switches += 1;
        Ok(())
    }

    fn create_projected_shroud_bind_group(
        &self,
        pipeline: &wgpu::RenderPipeline,
        projected: &crate::rendering::projected_shroud::FrozenProjectedShroudTexture,
    ) -> Arc<wgpu::BindGroup> {
        let layout = pipeline.get_bind_group_layout(3);
        let shroud_view = projected.texture_view();
        let shroud_sampler = projected.sampler();
        let cube_view = &self.fallback_textures.view_cube;
        let bind_group =
            self.gpu_device
                .wgpu_device()
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Projected W3D shroud texture bind group"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(shroud_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(cube_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(shroud_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(shroud_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(cube_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(shroud_sampler),
                        },
                    ],
                });
        Arc::new(bind_group)
    }

    fn material_pass_with_uv_offset(
        pass: &MaterialPassClass,
        offset: [f32; 2],
    ) -> MaterialPassClass {
        let mut pass = pass.clone();
        // C++ tread draw disables the automatic LinearOffset mapper and pushes
        // the runtime offset as custom UV state. The shader's static grid mapper
        // path is the existing per-draw uniform route for an absolute UV offset.
        pass.set_mapper_id(7);
        pass.set_mapper_arg(0, 1);
        pass.set_mapper_arg(1, 1);
        pass.set_mapper_arg(2, (offset[0] * 1000.0).round() as i32);
        pass.set_mapper_arg(3, (offset[1] * 1000.0).round() as i32);
        pass
    }

    fn draw_material_pass(
        &mut self,
        mesh: &MeshClass,
        prepared: &PreparedMeshModel,
        pass: &MaterialPassClass,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
        sorted_skin_positions: &mut Option<Arc<[glam::Vec4]>>,
        occlusion_mask: Option<OcclusionMaskLayer>,
    ) -> W3dResult<()> {
        let uv_override_pass = mesh
            .uv_offset_override()
            .map(|offset| Self::material_pass_with_uv_offset(pass, offset));
        let stage_masks = compute_stage_masks(pass);
        let pass = uv_override_pass.as_ref().unwrap_or(pass);

        let vertex_format = if prepared.is_skinned {
            VertexFormat::Skinned
        } else {
            VertexFormat::Basic
        };
        let force_two_sided = mesh.is_decal_instance
            || render_info.override_flags.intersects(
                RenderInfoOverrideFlags::FORCE_TWO_SIDED | RenderInfoOverrideFlags::DECAL_RENDERING,
            );

        // C++ Drawable::setStealthLook drives the instance opacity while
        // preserving the authored material.  Opaque W3D materials therefore
        // need a per-instance alpha variant. Keep testing opaque depth, but
        // don't punch a solid silhouette into the soft particle depth input.
        let mut pipeline_shader = pass.shader;
        if mesh.presentation_opacity() < 0.999 {
            if matches!(pass.shader.blend_mode(), MaterialBlendMode::Opaque) {
                pipeline_shader.set_alpha_blend_enable(true);
            }
            if occlusion_mask.is_none() {
                pipeline_shader.set_depth_mask(crate::rendering::shader_system::shader::DepthMaskType::Disable);
            }
        }

        let pipeline = self.pipeline_mgr.get_or_create_with_occlusion(
            &pipeline_shader,
            stage_masks.mask,
            prepared.is_skinned,
            render_info.lighting.is_some(),
            render_info.fog.is_some(),
            wgpu::PrimitiveTopology::TriangleList,
            vertex_format,
            self.color_format,
            self.depth_format,
            0,
            force_two_sided,
            occlusion_mask,
        );
        let pipeline_id = super::bind_cache::addr(&pipeline);
        let camera_binds = match resources.camera_slice.as_ref() {
            Some(slice) => WgpuMaterialBinds::camera_dynamic_from_slice(
                self.gpu_device.as_ref(),
                pipeline.as_ref(),
                0,
                slice,
                &mut self.dynamic_uniform_groups,
            ),
            None => {
                let slice = WgpuMaterialBinds::allocate_camera_slice(
                    self.gpu_device.as_ref(),
                    arena,
                    render_info,
                )?;
                let binds = WgpuMaterialBinds::camera_dynamic_from_slice(
                    self.gpu_device.as_ref(),
                    pipeline.as_ref(),
                    0,
                    &slice,
                    &mut self.dynamic_uniform_groups,
                );
                resources.camera_slice = Some(slice);
                binds
            }
        };
        self.bind_cache.record_lookup(camera_binds.created);

        let vertex_material = pass.get_vertex_material();
        let (mut material_diffuse, material_specular, material_emissive) =
            material_properties(vertex_material);
        // DX8Wrapper sets the Drawable's ambient and VertexMaterialClass applies
        // its own ambient coefficient (dx8wrapper.cpp:3034, vertmaterial.cpp:920).
        let drawable_additive_ambient = render_info
            .lighting
            .as_ref()
            .and_then(LightEnvironmentClass::drawable_material_ambient)
            .and_then(|ambient| {
                let material = vertex_material?;
                (material.use_lighting && material.ambient_color_source == ColorSourceType::Material)
                    .then(|| ambient * material.ambient)
            })
            .unwrap_or(Vec3::ZERO);
        let material_overrides = [
            render_info.alpha_override * if resources.skin_count > 0 { 1.0 } else { mesh.presentation_opacity() },
            render_info.material_pass_alpha_override,
            render_info.material_pass_emissive_override,
            0.0,
        ];
        let (visibility_alpha, visibility_falloff, is_explored) =
            mesh.frozen_fow_visibility().model_uniform_values();

        let model_binds = WgpuMaterialBinds::model(
            self.gpu_device.as_ref(),
            pipeline.as_ref(),
            MESH_MODEL_GROUP,
            &mesh.transform,
            render_info,
            stage_masks.mask,
            // Bits 13–15 select the refined stone finish, snow and grey variants.
            stage_masks.cube_mask | prepared.stone_mask,
            stage_masks.hints,
            stage_masks.alpha_mask,
            stage_masks.uv_channels,
            mesh.construction_front,
            material_diffuse,
            material_specular,
            material_emissive,
            material_overrides,
            drawable_additive_ambient,
            arena,
            Some(visibility_alpha),
            Some(visibility_falloff),
            Some(is_explored),
            Some(&self.live_csm),
            &mut self.model_groups,
        )?;

        resources.retain_buffer(Arc::clone(&camera_binds.buffer));
        resources.retain_buffer(Arc::clone(&model_binds.model_buffer));
        resources.retain_buffer(Arc::clone(&model_binds.lighting_buffer));

        let indirect_batch = resources.indirect_batch.filter(|batch| {
            batch.skinned == prepared.is_skinned
                && self.indirect.visible_buffer().is_some()
                && self.indirect.indirect_buffer().is_some()
        });
        let (uv_group, uv_offset): (Arc<wgpu::BindGroup>, u32) = if let Some(batch) = indirect_batch {
            // GPU-culled indirect batch: bind the dense visible instance span
            // and let the compute-pass instance count drive the draw.
            let visible = Arc::clone(self.indirect.visible_buffer().expect("checked above"));
            if batch.skinned {
                let gpu = Arc::clone(&self.gpu_device);
                let anim_library = self.animation_library.ensure_gpu_buffer(&gpu);
                let binds = WgpuMaterialBinds::skinned_group2_indirect(
                    self.gpu_device.as_ref(),
                    pipeline.as_ref(),
                    MESH_UV_GROUP,
                    &visible,
                    batch.out_base_mat4,
                    u32::from(batch.bone_count),
                    &anim_library,
                    Some(pass),
                    render_info.time,
                    arena,
                    &mut self.indirect_groups,
                )?;
                self.bind_cache.record_lookup(binds.created);
                resources.retain_buffer(Arc::clone(&binds.buffer));
                resources.retain_buffer(visible);
                (binds.bind_group, binds.offset)
            } else {
                let binds = WgpuMaterialBinds::rigid_group2_indirect(
                    self.gpu_device.as_ref(),
                    pipeline.as_ref(),
                    MESH_UV_GROUP,
                    &visible,
                    batch.out_base_mat4,
                    Some(pass),
                    render_info.time,
                    arena,
                    &mut self.indirect_groups,
                )?;
                self.bind_cache.record_lookup(binds.created);
                resources.retain_buffer(Arc::clone(&binds.buffer));
                resources.retain_buffer(visible);
                (binds.bind_group, binds.offset)
            }
        } else if prepared.is_skinned {
            let identity_palette = [Mat4::IDENTITY];
            let palette = mesh
                .bone_palette_view()
                .map(|view| view.matrices)
                .filter(|matrices| !matrices.is_empty())
                .unwrap_or(&identity_palette);

            // Single (unbatched) skinned meshes still render straight from
            // the GPU animation library: pack the two header matrices on the
            // stack and reference the shared persistent pose data.
            let mut single_lib_records = [Mat4::IDENTITY; 2];
            let single_pose = if resources.skin_stride == 0
                && mesh.bone_palette.is_empty()
            {
                mesh.gpu_anim_pose()
            } else {
                None
            };
            if let Some(pose) = single_pose {
                let mut normal = mesh.transform.inverse().transpose();
                normal.x_axis.w = mesh.presentation_opacity();
                normal.y_axis.w = f32::from_bits(pose.pose_a_base);
                normal.z_axis.w = f32::from_bits(pose.pose_b_base);
                normal.w_axis.w = pose.blend_t;
                single_lib_records[0] = mesh.transform;
                single_lib_records[1] = normal;
            }
            let (bones, instance_stride, palette_len_override) = if resources.skin_stride != 0 {
                let len = (resources.skin_stride == 2).then_some(resources.skin_palette_len);
                (&resources.skin_records[..], resources.skin_stride, len)
            } else if let Some(pose) = single_pose {
                (&single_lib_records[..], 2u32, Some(u32::from(pose.bone_count)))
            } else {
                (palette, 0u32, None)
            };
            let gpu = Arc::clone(&self.gpu_device);
            let anim_library = self.animation_library.ensure_gpu_buffer(&gpu);

            let binds = WgpuMaterialBinds::skinned_group2(
                self.gpu_device.as_ref(),
                pipeline.as_ref(),
                MESH_UV_GROUP,
                bones,
                instance_stride,
                &anim_library,
                palette_len_override,
                Some(pass),
                render_info.time,
                arena,
                &mut self.skinned_groups,
            )?;
            self.bind_cache.record_lookup(binds.created);
            resources.retain_buffer(Arc::clone(&binds.bones_buffer));
            resources.retain_buffer(Arc::clone(&binds.uv_transform_buffer));
            (binds.bind_group, binds.offset)
        } else {
            let dummy = self.rigid_dummy_instances();
            let uv_transform_binds = WgpuMaterialBinds::uv_transform_dynamic(
                self.gpu_device.as_ref(),
                pipeline.as_ref(),
                MESH_UV_GROUP,
                Some(pass),
                render_info.time,
                arena,
                &mut self.dynamic_uniform_groups,
                &mut resources.rigid_uv,
                &dummy,
            )?;
            self.bind_cache.record_lookup(uv_transform_binds.created);
            resources.retain_buffer(uv_transform_binds.buffer);
            (uv_transform_binds.bind_group, uv_transform_binds.offset)
        };

        let vertex_colors = self.vertex_color_buffers(pass);
        for buffer in &vertex_colors {
            resources.retain_buffer(Arc::clone(buffer));
        }
        let material_group = self.create_material_bind_group(&pipeline, pass, vertex_colors);

        if pass
            .diffuse_vertex_colors
            .as_ref()
            .map(|colors| !colors.is_empty())
            .unwrap_or(false)
            || pass
                .illumination_vertex_colors
                .as_ref()
                .map(|colors| !colors.is_empty())
                .unwrap_or(false)
        {
            self.stats.vertex_color_passes += 1;
        }

        let sorting = mesh.model.as_ref().is_some_and(|model| {
            self.renderer_3d.as_ref().map(|r3d| {
                DX8FVFCategoryContainer::sorting_for_mesh(r3d, model.flags, mesh.get_sort_level())
            }).unwrap_or(false)
        });
        if sorting && occlusion_mask.is_none() {
            // C++ Insert_Triangles keeps the world and view transforms the
            // node was drawn with; Flush_Sorting_Pool sorts by their product.
            let world_view = render_info.camera.get_cached_view_matrix() * mesh.transform;
            let mut groups = Vec::with_capacity(MESH_MODEL_GROUP as usize + 1);
            groups.push(Arc::clone(&camera_binds.bind_group));
            groups.extend([material_group, uv_group, model_binds.bind_group]);
            let offsets = vec![
                vec![camera_binds.offset],
                Vec::new(),
                vec![uv_offset],
                model_binds.offsets.to_vec(),
            ];
            let posed_positions = if prepared.is_skinned {
                let identity_palette = [Mat4::IDENTITY];
                let cpu_palette = mesh.bone_palette_view()
                    .map(|view| view.matrices)
                    .filter(|matrices| !matrices.is_empty());
                let lib_palette;
                let palette = match cpu_palette {
                    Some(p) => p,
                    None => match mesh.gpu_anim_pose() {
                        Some(pose) => {
                            lib_palette = self.animation_library.pose_a_slice(pose);
                            lib_palette
                        }
                        None => &identity_palette,
                    },
                };
                Some(Arc::clone(sorted_skin_positions.get_or_insert_with(|| {
                    ww3d_gpu::skin_sorting_positions(&prepared.positions, &prepared.influences, palette)
                })))
            } else {
                None
            };
            self.enqueue_sorted_material_pass(
                prepared,
                pass,
                &pipeline,
                groups,
                offsets,
                world_view,
                posed_positions,
            );
        } else {
            resources.set_pipeline(render_pass, pipeline);
            resources.set_bind_group_with_offsets(
                render_pass,
                0,
                Arc::clone(&camera_binds.bind_group),
                &[camera_binds.offset],
            );
            resources.set_bind_group(render_pass, MESH_TEXTURE_GROUP, material_group);
            resources.set_bind_group_with_offsets(
                render_pass,
                MESH_UV_GROUP,
                uv_group,
                &[uv_offset],
            );
            resources.set_bind_group_with_offsets(
                render_pass,
                MESH_MODEL_GROUP,
                model_binds.bind_group,
                &model_binds.offsets,
            );
            if let Some(batch) = indirect_batch {
                let pass_index = pass.get_pass_index();
                // Indirect batches only plan single-pass models; pass 0 owns
                // the whole index range the args were built from.
                if pass_index == 0 && prepared.index_buffer.is_some()
                    && let Some(indirect_buf) = self.indirect.indirect_buffer()
                {
                    let indirect_buf = Arc::clone(indirect_buf);
                    resources.retain_buffer(Arc::clone(&indirect_buf));
                    render_pass.draw_indexed_indirect(&indirect_buf, batch.indirect_byte_offset);
                    self.stats.draw_calls += 1;
                    self.stats.triangles_rendered +=
                        prepared.pass_index_ranges[0].1 / 3 * batch.input_count;
                } else {
                    self.issue_draw_call(prepared, pass, render_pass, batch.input_count);
                }
            } else {
                let instances = resources.skin_count.max(1);
                self.issue_draw_call(prepared, pass, render_pass, instances);
            }
        }

        self.stats.material_passes += 1;
        self.stats.shader_switches += 1;
        if stage_masks.mask != 0 {
            self.stats.texture_switches += 1;
        }
        Ok(())
    }

    /// C++ `SortingRendererClass::Insert_Triangles` for one material pass.
    fn enqueue_sorted_material_pass(
        &mut self,
        prepared: &PreparedMeshModel,
        pass: &MaterialPassClass,
        pipeline: &Arc<wgpu::RenderPipeline>,
        bind_groups: Vec<Arc<wgpu::BindGroup>>,
        bind_group_offsets: Vec<Vec<u32>>,
        world_view: Mat4,
        skinned_positions: Option<Arc<[glam::Vec4]>>,
    ) {
        let pass_index = pass.get_pass_index();
        let (start_index, count) = prepared
            .pass_index_ranges
            .get(pass_index)
            .copied()
            .unwrap_or((0, 0));
        if prepared.index_buffer.is_none() || count < 3 {
            return;
        }
        self.sorting.insert_triangles(ww3d_gpu::SortingNode {
            state: ww3d_gpu::SortingState {
                vertex_buffer: Arc::clone(&prepared.vertex_buffer),
                pipeline: Arc::clone(pipeline),
                bind_groups,
                bind_group_offsets,
            },
            geometry: ww3d_gpu::SortingGeometry {
                positions: Arc::clone(&prepared.positions),
                skinned_positions,
                indices: Arc::clone(&prepared.indices),
                index_range: start_index..start_index + count,
                world_view,
            },
        });
    }

    // helper slots intentionally minimal; temporary bindings are stored in local vectors to ensure
    // they outlive the render pass borrow.

    fn issue_draw_call(
        &mut self,
        prepared: &PreparedMeshModel,
        pass: &MaterialPassClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        instances: u32,
    ) {
        // Get the pass index for filtering
        let pass_index = pass.get_pass_index();
        // C++ DX8 mesh rendering semantics (MeshClass::Render_Material_Pass /
        // DX8PolygonRendererList): a material pass only re-draws polygon
        // renderers authored for that pass index. The base pass (0) owns the
        // geometry ranges resolved in `compute_pass_index_ranges`; a pass with
        // no authored range (pass_index >= ranges.len() or a (start, 0) entry)
        // owns no geometry and must not fall back to re-drawing the whole
        // mesh with the wrong pass state.
        let (start_index, count) = if pass_index < prepared.pass_index_ranges.len() {
            prepared.pass_index_ranges[pass_index]
        } else {
            (0, 0)
        };
        if prepared.index_buffer.is_some() && count > 0 {
            // Draw only the indices for this specific pass
            render_pass.draw_indexed(start_index..start_index + count, 0, 0..instances);
            self.stats.draw_calls += 1;
            self.stats.triangles_rendered += count / 3 * instances;
        } else if count > 0 {
            // For non-indexed rendering, we can't easily filter by pass
            render_pass.draw(0..prepared.vertex_count, 0..instances);
            self.stats.draw_calls += 1;
            self.stats.triangles_rendered += prepared.vertex_count / 3 * instances;
        }
    }

    fn vertex_color_buffers(&mut self, pass: &MaterialPassClass) -> [Arc<wgpu::Buffer>; 2] {
        let device = self.gpu_device.wgpu_device();
        let mut storage = |colors: &Option<Vec<Vec4>>, label, empty| {
            colors.as_ref().filter(|colors| !colors.is_empty()).map_or(empty, |colors| {
                let bytes = bytemuck::cast_slice::<Vec4, u8>(colors);
                self.bind_cache.color_buffer(bytes, || {
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents: bytes,
                        usage: wgpu::BufferUsages::STORAGE,
                    })
                })
            })
        };
        [
            storage(
                &pass.diffuse_vertex_colors,
                "MeshManager Diffuse Vertex Colors",
                Arc::clone(&self.empty_vertex_color_buffer),
            ),
            storage(
                &pass.illumination_vertex_colors,
                "MeshManager Illumination Vertex Colors",
                Arc::clone(&self.empty_illumination_buffer),
            ),
        ]
    }

    fn create_material_bind_group(
        &mut self,
        pipeline: &Arc<wgpu::RenderPipeline>,
        pass: &MaterialPassClass,
        colors: [Arc<wgpu::Buffer>; 2],
    ) -> Arc<wgpu::BindGroup> {
        let stages = std::array::from_fn(|stage| self.stage_resources_for(pass, stage));
        let device = self.gpu_device.wgpu_device();
        self.bind_cache.texture_group(
            pipeline,
            MESH_TEXTURE_GROUP,
            stages,
            colors,
            |stages, colors| {
                let layout = pipeline.get_bind_group_layout(MESH_TEXTURE_GROUP);
                let mut entries = Vec::with_capacity(MAX_TEXTURE_STAGES * 3 + 2);
                for (offset, stage) in stages.iter().enumerate() {
                    let binding = (offset * 3) as u32;
                    entries.extend([
                        wgpu::BindGroupEntry {
                            binding,
                            resource: wgpu::BindingResource::TextureView(&stage.view_2d),
                        },
                        wgpu::BindGroupEntry {
                            binding: binding + 1,
                            resource: wgpu::BindingResource::TextureView(&stage.view_cube),
                        },
                        wgpu::BindGroupEntry {
                            binding: binding + 2,
                            resource: wgpu::BindingResource::Sampler(&stage.sampler),
                        },
                    ]);
                }
                for (index, color) in colors.iter().enumerate() {
                    entries.push(wgpu::BindGroupEntry {
                        binding: MESH_DIFFUSE_COLOR_BINDING + index as u32,
                        resource: color.as_entire_binding(),
                    });
                }
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("MeshManager Material Bind Group"),
                    layout: &layout,
                    entries: &entries,
                })
            },
        )
    }

    fn stage_resources_for(&mut self, pass: &MaterialPassClass, stage: usize) -> StageResources {
        let texture_opt = pass.get_texture(stage);
        let resources = if let Some(texture) = texture_opt {
            if let Some(gpu_texture) = texture.gpu_texture.as_ref() {
                let sampler = self.stage_sampler(&texture.stage_settings);
                StageResources {
                    view_2d: self.bind_cache.texture_view(gpu_texture, texture.gpu_view()),
                    view_cube: self.fallback_textures.view_cube.clone(),
                    sampler,
                }
            } else if let Some(view) =
                if texture.raw_pixels().is_empty() && texture.dds_data().is_none() {
                    self.texture_lookup_key.clear();
                    self.texture_lookup_key.push_str(texture.get_name());
                    self.texture_lookup_key.make_ascii_lowercase();
                    self.gpu_texture_views
                        .get(self.texture_lookup_key.as_str())
                        .cloned()
                } else {
                    self.ensure_owned_gpu_texture_view(texture)
                }
            {
                let sampler = self.stage_sampler(&texture.stage_settings);
                StageResources {
                    view_2d: view,
                    view_cube: self.fallback_textures.view_cube.clone(),
                    sampler,
                }
            } else {
                // W3D placeholder pass texture (name only, no pixels/view):
                // resolve it through the host-installed archive-backed provider
                // (C++ WW3DAssetManager::Get_Texture parity) and upload the
                // hydrated pixels through the same first-bind path. A provider
                // miss is a true archive miss: bind the magenta missing
                // texture (MissingTexture::_Create_Missing_Surface,
                // missingtexture.cpp / dx8wrapper.cpp:2889), never white.
                match self
                    .pass_texture_provider
                    .as_ref()
                    .and_then(|provider| provider(texture.get_name()))
                {
                    Some(hydrated) => {
                        if let Some(view) = self.ensure_gpu_texture_view(&hydrated) {
                            let sampler = self.stage_sampler(&hydrated.stage_settings);
                            StageResources {
                                view_2d: view,
                                view_cube: self.fallback_textures.view_cube.clone(),
                                sampler,
                            }
                        } else {
                            self.warn_fallback_bind_once(
                                texture.get_name(),
                                "hydrated payload rejected (unsupported format or undersized)",
                            );
                            self.fallback_stage_resources()
                        }
                    }
                    None => {
                        self.warn_fallback_bind_once(
                            texture.get_name(),
                            "archive miss (provider returned no texture)",
                        );
                        self.fallback_stage_resources()
                    }
                }
            }
        } else {
            self.fallback_stage_resources()
        };
        resources
    }

    /// Shared sampler for a texture stage's sampler state.
    fn stage_sampler(&mut self, settings: &TextureStageSettings) -> Arc<wgpu::Sampler> {
        let desc = sampler_descriptor_for_settings(settings, self.mesh_filter);
        let device = Arc::clone(&self.gpu_device);
        self.bind_cache
            .sampler(&desc, || device.wgpu_device().create_sampler(&desc))
    }

    /// The shared magenta missing texture. Every true miss funnels through
    /// here (see `stage_resources_for`); white is never a fallback.
    fn fallback_stage_resources(&self) -> StageResources {
        StageResources {
            view_2d: self.fallback_textures.view_2d.clone(),
            view_cube: self.fallback_textures.view_cube.clone(),
            sampler: self.default_sampler.clone(),
        }
    }

    /// Warn once per (texture name, reason) when a pass texture fails to
    /// resolve and the magenta missing texture is bound instead. C++ logs the
    /// miss once at the asset-manager layer; without the dedup this fires
    /// per stage per frame.
    fn warn_fallback_bind_once(&mut self, texture_name: &str, reason: &'static str) {
        if self
            .fallback_bind_warnings
            .insert((texture_name.to_ascii_lowercase(), reason), ())
            .is_none()
        {
            warn!(
                "Mesh pass texture '{}' unresolved ({}); binding magenta missing texture",
                texture_name, reason
            );
        }
    }

    /// Upload a pass texture on first bind and cache its view by name.
    /// DDS textures retain their authored levels and use BC when enabled on
    /// the actual device; otherwise each level is decoded to RGBA8.
    /// All formats are uploaded as Unorm to preserve DX8 gamma-space math.
    fn ensure_gpu_texture_view(
        &mut self,
        texture: &TextureClass,
    ) -> Option<Arc<wgpu::TextureView>> {
        let key = texture.get_name().to_ascii_lowercase();
        if let Some(view) = self.gpu_texture_views.get(&key) {
            return Some(Arc::clone(view));
        }

        let view = self.upload_gpu_texture_view(texture)?;
        self.gpu_texture_views.insert(key, Arc::clone(&view));
        Some(view)
    }

    fn ensure_owned_gpu_texture_view(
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
                self.gpu_device.wgpu_device(), self.gpu_device.queue(), texture.get_name(), dds,
            ).ok()?;
            return Some(self.bind_cache.texture_view(&gpu_texture, None));
        }
        let pixels = texture.raw_pixels();
        let (width, height) = (texture.width, texture.height);
        if pixels.is_empty() || width == 0 || height == 0 {
            return None;
        }
        let wgpu_format = match texture.format {
            crate::texture_system::TextureFormat::Rgba8Unorm
            | crate::texture_system::TextureFormat::Rgba8UnormSrgb => wgpu::TextureFormat::Rgba8Unorm,
            crate::texture_system::TextureFormat::Bgra8Unorm
            | crate::texture_system::TextureFormat::Bgra8UnormSrgb => wgpu::TextureFormat::Bgra8Unorm,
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
        let view = Arc::new(gpu_texture.create_view(&wgpu::TextureViewDescriptor::default()));

        Some(view)
    }

    pub fn render_polygon_renderer<'rp>(
        &mut self,
        polygon_renderer: &'rp Arc<DX8PolygonRendererClass>,
        render_pass: &mut wgpu::RenderPass<'rp>,
    ) -> W3dResult<()> {
        if let Some(ref vertex_buffer) = polygon_renderer.vertex_buffer {
            render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
        }

        if let Some(ref index_buffer) = polygon_renderer.index_buffer {
            render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..polygon_renderer.index_count, 0, 0..1);
            self.stats.draw_calls += 1;
            self.stats.triangles_rendered += polygon_renderer.index_count / 3;
        } else {
            render_pass.draw(0..polygon_renderer.vertex_count, 0..1);
            self.stats.draw_calls += 1;
            self.stats.triangles_rendered += polygon_renderer.vertex_count / 3;
        }

        Ok(())
    }

    fn render_texture_category(
        &mut self,
        category: &Arc<DX8TextureCategoryClass>,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<()> {
        let tasks = {
            let mut guard = category
                .render_tasks
                .lock()
                .expect("texture category render tasks mutex poisoned");
            if guard.is_empty() {
                return Ok(());
            }
            std::mem::take(&mut *guard)
        };

        for task in tasks {
            self.render_mesh(&task.mesh, render_info, render_pass, arena, resources)?;
        }
        Ok(())
    }

    fn render_fvf_category_container(
        &mut self,
        container: &DX8FVFCategoryContainer,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<()> {
        for category in container.texture_categories.values() {
            self.render_texture_category(category, render_info, render_pass, arena, resources)?;
        }
        Ok(())
    }

    fn render_delayed_passes(
        &mut self,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<()> {
        if let Some((entries, sort_levels)) = self.renderer_3d.as_ref().and_then(|r| StaticSortManager::snapshot_static_sort_list(r)) {
            let mut buckets: BTreeMap<u32, Vec<StaticSortEntry>> = BTreeMap::new();
            for (entry, sort_level) in entries.into_iter().zip(sort_levels) {
                buckets.entry(sort_level).or_default().push(entry);
            }

            for (_level, bucket_entries) in buckets.into_iter().rev() {
                for entry in bucket_entries {
                    if let Some(mesh) = entry.mesh_arc() {
                        self.render_mesh(&mesh, render_info, render_pass, arena, resources)?;
                    } else {
                        let render_obj = entry.render_object();
                        render_obj.render(render_info)?;
                    }
                }
            }
        }

        Ok(())
    }

    pub fn flush_static_sort_lists(
        &mut self,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
    ) -> W3dResult<()> {
        let mut resources = RenderPassResources::default();
        self.render_delayed_passes(render_info, render_pass, arena, &mut resources)?;
        if let Some(r3d) = self.renderer_3d.as_ref() { StaticSortManager::flush_static_sort_list(r3d); }
        Ok(())
    }

    pub fn add_decal_to_queue(&mut self, decal: Arc<MeshClass>) {
        self.decal_queue.push(decal);
    }

    pub fn register_fvf_container(&mut self, container: Arc<DX8FVFCategoryContainer>) {
        self.fvf_containers.push(container);
    }

    /// One rigid/skin container per sorting bit. C++ reuses a container with the same `Is_Sorting`.
    pub fn ensure_sorting_container(&mut self, sorting: bool) {
        if self
            .fvf_containers
            .iter()
            .any(|container| container.is_sorting() == sorting)
        {
            return;
        }
        self.fvf_containers
            .push(Arc::new(DX8FVFCategoryContainer::with_sorting(sorting)));
    }

    pub fn render_decal_queue(
        &mut self,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
    ) -> W3dResult<()> {
        if self.decal_queue.is_empty() {
            return Ok(());
        }

        let camera_pos = render_info.camera.get_position();
        self.decal_queue.sort_by(|a, b| {
            let dist_a = a.get_bounding_sphere().center.distance(camera_pos);
            let dist_b = b.get_bounding_sphere().center.distance(camera_pos);
            dist_b
                .partial_cmp(&dist_a)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let decals = std::mem::take(&mut self.decal_queue);
        let mut resources = RenderPassResources::default();
        for decal in decals {
            self.render_mesh(&decal, render_info, render_pass, arena, &mut resources)?;
        }
        Ok(())
    }

    pub fn render_all_fvf_containers(
        &mut self,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
    ) -> W3dResult<()> {
        let mut resources = RenderPassResources::default();
        let containers = self.fvf_containers.clone();
        for container in &containers {
            self.render_fvf_category_container(
                container,
                render_info,
                render_pass,
                arena,
                &mut resources,
            )?;
        }
        Ok(())
    }

    pub fn clear_frame_data(&mut self) {
        self.decal_queue.clear();
        self.fvf_containers.clear();
    }
}

#[cfg(test)]
mod per_mesh_lighting_tests {
    use super::*;
    use crate::rendering::camera_system::CameraClass;
    use crate::rendering::lighting_system::LightEnvironmentClass;

    #[test]
    fn rounded_stone_keeps_split_uvs_and_a_continuous_ridge() {
        for name in ["Art/Textures/PMRocks02.dds", "PRgrey.tga", "PMlsclusters_D.tga", "PMRocksnow"] {
            assert!(stone_texture(name));
        }
        for name in ["PMWallStn1.tga", "rockets", "PMRocks02_logo.dds"] {
            assert!(!stone_texture(name));
        }
        let mut data = Vec::new();
        for (x, y, u) in [(-1., 1., 0.), (1., 1., 0.), (0., 0., 0.),
                          (-1., 1., 1.), (1., 1., 1.), (0., 2., 1.)] {
            data.extend([x, y, 0., x, 1., 0., u, 0., 0., 0., 0., 0., 0., 0.]);
        }
        let (mesh, indices) = round_stones(&data, &[0, 1, 2, 4, 3, 5], false).unwrap();
        assert_eq!(indices.len(), 24);
        assert!(indices.iter().all(|&i| (i as usize) < mesh.len() / 14));
        let a = &mesh[6 * 14..7 * 14];
        let b = &mesh[9 * 14..10 * 14];
        assert_eq!(a[..6], b[..6]);
        assert!(a[1] > 0.95 && a[6] == 0. && b[6] == 1.);
        assert!(mesh[2 * 14 + 1] < 0.);
        assert_eq!(data[2 * 14 + 1], 0.);
        assert!(round_stones(&data, &[0, 1, 100], false).is_none());
    }

    #[test]
    fn consecutive_commands_require_matching_pipeline_slot_handle_and_offsets() {
        let mut state = ConsecutiveCommandState::default();
        let pipeline = Arc::new(11);
        let group = Arc::new(21);
        assert!(state.pipeline_needs_set(&pipeline));
        assert!(!state.pipeline_needs_set(&pipeline));
        for slot in 0..4 {
            for offsets in [&[][..], &[0], &[256], &[256, 0], &[256, 512]] {
                assert!(state.group_needs_set(slot, &group, offsets));
                assert!(!state.group_needs_set(slot, &group, offsets));
            }
        }
        assert!(state.group_needs_set(1, &Arc::new(21), &[256, 512]));
        assert!(state.group_needs_set(2, &group, &[256, 512, 0]));
        assert!(state.group_needs_set(2, &group, &[256, 512]));
        assert!(!state.group_needs_set(0, &group, &[256, 512]));
        assert!(state.pipeline_needs_set(&Arc::new(12)));
        for slot in 0..4 {
            assert!(state.group_needs_set(slot, &group, &[256, 512]));
        }
    }

    #[test]
    fn replacement_changes_pixels_through_real_mesh_draw() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("material draw test requires a GPU adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            ..wgpu::DeviceDescriptor::default()
        }))
        .unwrap();
        let gpu = Arc::new(GpuDevice::from_shared(Arc::new(device), Arc::new(queue)));
        let mut manager = MeshRenderManager::new(Arc::clone(&gpu));
        manager.set_render_formats(
            wgpu::TextureFormat::Rgba8Unorm,
            Some(wgpu::TextureFormat::Depth32Float),
        );
        let mut old = TextureClass::new("same-name", 1, 1);
        old.replace_pixels(vec![255, 0, 0, 255]).unwrap();
        let mut new = TextureClass::new("same-name", 1, 1);
        new.replace_pixels(vec![0, 0, 255, 255]).unwrap();
        let old = Arc::new(old);
        let new = Arc::new(new);
        let mut material = MaterialPassClass::new();
        material.set_texture(0, Arc::clone(&old));
        material.shader.set_texturing_enable(true);
        let mut model = MeshModelClass::new("material-draw");
        model.vertices = [(-2.0, -2.0), (2.0, -2.0), (0.0, 2.0)]
            .into_iter()
            .map(|(x, y)| W3dVectorStruct { x, y, z: 0.0 })
            .collect();
        model.triangles.push(W3dTriangleStruct {
            vindex: [0, 1, 2],
            attributes: 0,
            normal: W3dVectorStruct {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            distance: 0.0,
        });
        model.vertex_count = 3;
        model.index_count = 3;
        model.material_passes.push(material.clone());
        model.material_batches.push(MeshMaterialBatch {
            source_pass_index: 0,
            material_pass: material,
            face_indices: vec![0],
        });
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::new(model));
        let mut camera = CameraClass::new();
        camera.set_clip_planes(0.1, 100.0);
        camera.set_view_matrix(Mat4::look_at_rh(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::ZERO,
            Vec3::Y,
        ));
        camera.set_projection_matrix(Mat4::perspective_rh(1.0, 1.0, 0.1, 100.0));
        let info = RenderInfoClass::new(Arc::new(camera));
        let mut arena = Some(
            crate::rendering::frame_uniform_arena::FrameUniformArena::new(&gpu, 1 << 20),
        );
        let mut draw = |manager: &mut MeshRenderManager, mesh: &MeshClass, replace_arena: bool| -> [u8; 4] {
            if replace_arena {
                drop(arena.take());
                arena = Some(crate::rendering::frame_uniform_arena::FrameUniformArena::new(&gpu, 1 << 20));
            }
            let arena = arena.as_mut().unwrap();
            arena.reset();
            manager.begin_frame_caches();
            let size = wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            };
            let make_target = |format, usage| {
                gpu.wgpu_device().create_texture(&wgpu::TextureDescriptor {
                    label: Some("material-draw-test"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
            };
            let color = make_target(
                wgpu::TextureFormat::Rgba8Unorm,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            );
            let depth = make_target(
                wgpu::TextureFormat::Depth32Float,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            );
            let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
            let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
            // The same frame arena remains alive across draws, as in the renderer.
            let mut encoder = gpu
                .wgpu_device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            {
                let mut render = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("material-draw-test"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &color_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                    multiview_mask: None,
                });
                manager
                    .render_pass(
                        &mut render,
                        &[Arc::new(mesh.clone())],
                        &[],
                        &info,
                        arena,
                    )
                    .unwrap();
            }
            let readback = gpu.wgpu_device().create_buffer(&wgpu::BufferDescriptor {
                label: Some("material-draw-readback"),
                size: 256 * 64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                color.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(64),
                    },
                },
                size,
            );
            gpu.queue().submit(Some(encoder.finish()));
            let slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
            gpu.wgpu_device()
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            rx.recv().unwrap().unwrap();
            let data = slice.get_mapped_range().unwrap();
            let offset = 32 * 256 + 32 * 4;
            let result = data[offset..offset + 4].try_into().unwrap();
            drop(data);
            readback.unmap();
            result
        };
        let red = draw(&mut manager, &mesh, false);
        mesh.replace_texture(&old, &new);
        let blue = draw(&mut manager, &mesh, false);
        assert!(
            red[0] > red[2] + 8,
            "original texture must draw red: {red:?}"
        );
        assert!(
            blue[2] > blue[0] + 8,
            "replacement texture must draw blue: {blue:?}"
        );

        // Draw materials obtained from real W3D chunks through the same GPU path.
        fn chunk(kind: ww3d_core::W3DChunkType, nested: bool, body: Vec<u8>) -> Vec<u8> {
            let mut out = kind.as_u32().to_le_bytes().to_vec();
            out.extend_from_slice(&(body.len() as u32 | if nested { 0x8000_0000 } else { 0 }).to_le_bytes());
            out.extend(body);
            out
        }
        fn words(values: &[u32]) -> Vec<u8> {
            values.iter().flat_map(|v| v.to_le_bytes()).collect()
        }
        fn fixture(flags: u32, wrapped: bool) -> Vec<u8> {
            use ww3d_core::W3DChunkType as C;
            let mut header = words(&[0x30000, flags]);
            header.extend_from_slice(b"Mesh\0\0\0\0\0\0\0\0\0\0\0\0");
            header.extend_from_slice(&[0; 16]);
            header.extend(words(&[1, 3, 0, 0, 0, 0, 0, 7, 1]));
            header.extend_from_slice(&[0; 40]);
            let mut vmat = words(&[4 << 16]);
            vmat.extend_from_slice(&[255, 255, 255, 0, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            vmat.extend(words(&[0, 1.0f32.to_bits(), 0]));
            let material = chunk(C::VertexMaterial, true, [
                chunk(C::VertexMaterialName, false, b"Animated\0".to_vec()),
                chunk(C::VertexMaterialInfo, false, vmat),
                chunk(C::VertexMapperArgs0, false, b"UPerSec=0.25;VPerSec=-0.5\0".to_vec()),
            ].concat());
            let pass = chunk(C::MaterialPass, true, [
                chunk(C::VertexMaterialIds, false, words(&[0])),
                chunk(C::ShaderIds, false, words(&[0])),
                chunk(C::Dcg, false, vec![255; 12]),
            ].concat());
            let materials = [
                chunk(C::MaterialInfo, false, words(&[1, 1, 1, 0])),
                chunk(C::Shaders, false, vec![3, 1, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]),
                chunk(C::VertexMaterials, true, material),
                pass,
            ].concat();
            let mut body = chunk(C::MeshHeader3, false, header);
            let vertex_bits: Vec<u32> = [-2.0f32, -2.0, 0.0, 2.0, -2.0, 0.0, 0.0, 2.0, 0.0].iter().map(|v| v.to_bits()).collect();
            body.extend(chunk(C::Vertices, false, words(&vertex_bits)));
            let normal_bits: Vec<u32> = [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0].iter().map(|v| v.to_bits()).collect();
            body.extend(chunk(C::VertexNormals, false, words(&normal_bits)));
            body.extend(chunk(C::Triangles, false, words(&[0, 1, 2, 0, 0, 0, 1.0f32.to_bits(), 0])));
            if wrapped {
                body.extend(chunk(C::PrelitVertex, true, materials.clone()));
                body.extend(chunk(C::PrelitLightmapMultiPass, true, materials));
            } else {
                body.extend(materials);
            }
            chunk(C::Mesh, true, body)
        }
        let vertex = ww3d_core::w3d_format::W3D_MESH_FLAG_PRELIT_VERTEX;
        let multipass = ww3d_core::w3d_format::W3D_MESH_FLAG_PRELIT_LIGHTMAP_MULTI_PASS;
        let mut draw_fixture = |manager: &mut MeshRenderManager, flags, wrapped, replace_arena| {
            let mut assets = ww3d_assets::AssetManager::new();
            assets.load_w3d_from_bytes(&fixture(flags, wrapped)).unwrap();
            let prototype = assets.get_prototype_as::<ww3d_assets::prototypes::MeshPrototype>("Mesh").unwrap();
            let expected = if flags & multipass != 0 {
                Some(ww3d_core::PrelitMode::LightmapMultiPass)
            } else if flags & vertex != 0 {
                Some(ww3d_core::PrelitMode::Vertex)
            } else {
                None
            };
            assert_eq!(prototype.selected_prelit_mode, expected);
            let mut model = MeshModelClass::from_mesh_prototype(prototype, None).unwrap();
            let material = model.material_passes[0].clone();
            assert_eq!(material.vertex_material.as_ref().unwrap().use_lighting, expected != Some(ww3d_core::PrelitMode::Vertex));
            assert_eq!(material.mapper_id, 4);
            assert_eq!(material.mapper_args, [250, -500, 0, 0]);
            model.material_batches.push(MeshMaterialBatch {
                source_pass_index: 0,
                material_pass: material,
                face_indices: vec![0],
            });
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::new(model));
            draw(manager, &mesh, replace_arena)
        };
        let selected = draw_fixture(&mut manager, vertex | multipass, true, false);
        let ordinary = draw_fixture(&mut manager, 0, false, false);
        let vertex_only = draw_fixture(&mut manager, vertex, true, false);
        let replaced_arena_selected = draw_fixture(&mut manager, vertex | multipass, true, true);
        assert_eq!(selected, ordinary, "selected multipass must light like ordinary geometry");
        assert!(vertex_only[0] > selected[0] + 8, "vertex-lit output {vertex_only:?} must differ from dynamically lit {selected:?}");
        assert_eq!(replaced_arena_selected, selected, "replacing the uniform arena must not bind an old page");
    }

    #[test]
    fn replaced_polygon_batch_selects_new_gpu_texture_and_preserves_peer() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("material-binding integration test requires a GPU adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let gpu = Arc::new(GpuDevice::from_shared(Arc::new(device), Arc::new(queue)));
        let mut manager = MeshRenderManager::new(gpu);
        let mut red = TextureClass::new("same.tga", 1, 1);
        red.replace_pixels(vec![255, 0, 0, 255]).unwrap();
        let mut blue = TextureClass::new("same.tga", 1, 1);
        blue.replace_pixels(vec![0, 0, 255, 255]).unwrap();
        let red = Arc::new(red);
        let blue = Arc::new(blue);
        let mut pass = MaterialPassClass::new();
        pass.set_texture(0, Arc::clone(&red));
        let red_view = manager.stage_resources_for(&pass, 0).view_2d;
        let mut model = MeshModelClass::new("source");
        model.material_passes.push(pass.clone());
        model.material_batches.push(MeshMaterialBatch {
            source_pass_index: 0,
            material_pass: pass,
            face_indices: vec![0],
        });
        model.triangles.push(W3dTriangleStruct {
            vindex: [0, 1, 2],
            attributes: 0,
            normal: W3dVectorStruct {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            distance: 0.0,
        });
        let shared = Arc::new(model);
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::clone(&shared));
        mesh.replace_texture(&red, &blue);
        let (_, _, updated) = material_batch_index_data(mesh.model.as_ref().unwrap()).unwrap();
        let (_, _, original) = material_batch_index_data(&shared).unwrap();
        let updated_view = manager.stage_resources_for(&updated[0], 0).view_2d;
        let original_view = manager.stage_resources_for(&original[0], 0).view_2d;
        assert!(!Arc::ptr_eq(&updated_view, &red_view));
        assert!(Arc::ptr_eq(&original_view, &red_view));
    }

    #[test]
    fn distinct_same_name_owned_textures_have_distinct_gpu_views() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("texture-cache integration test requires a GPU adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let gpu = Arc::new(GpuDevice::from_shared(Arc::new(device), Arc::new(queue)));
        let mut first = MeshRenderManager::new(Arc::clone(&gpu));
        let mut second = MeshRenderManager::new(gpu);
        let mut red = TextureClass::new("same.tga", 1, 1);
        red.replace_pixels(vec![255, 0, 0, 255]).unwrap();
        let mut blue = TextureClass::new("same.tga", 1, 1);
        blue.replace_pixels(vec![0, 0, 255, 255]).unwrap();
        let red = Arc::new(red);
        let blue = Arc::new(blue);
        let mut pass = MaterialPassClass::new();
        pass.set_texture(0, Arc::clone(&red));
        let red_view = first.stage_resources_for(&pass, 0).view_2d;
        let red_again = first.stage_resources_for(&pass, 0).view_2d;
        assert!(Arc::ptr_eq(&red_view, &red_again));
        pass.set_texture(0, Arc::clone(&blue));
        let blue_view = first.stage_resources_for(&pass, 0).view_2d;
        assert!(
            !Arc::ptr_eq(&red_view, &blue_view),
            "same-name textures must not alias"
        );
        let red_owner = Arc::downgrade(&red);
        drop(red);
        assert!(
            red_owner.upgrade().is_none(),
            "the renderer must not retain the world texture"
        );
        let peer_view = second.stage_resources_for(&pass, 0).view_2d;
        assert!(!Arc::ptr_eq(&blue_view, &peer_view));
        drop(first);
        assert!(Arc::ptr_eq(
            &peer_view,
            &second.stage_resources_for(&pass, 0).view_2d
        ));
    }

    #[test]
    fn first_bind_texture_cache_reuses_views_within_its_renderer_only() {
        // C++ assetmgr.cpp:1030-1050 looks up the lowercase name before
        // creating a texture. WGPU resources additionally belong to a device.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("texture-cache integration test requires a GPU adapter");
        // STANDALONE DEVICE: offscreen texture-cache test, not on the game path.
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_defaults(),
            label: Some("texture-cache-ownership-test"),
            ..Default::default()
        }))
        .unwrap();
        let gpu = Arc::new(GpuDevice::from_shared(Arc::new(device), Arc::new(queue)));
        let mut first = MeshRenderManager::new(Arc::clone(&gpu));
        let mut second = MeshRenderManager::new(gpu);
        let mut texture = TextureClass::new("Unit.TGA", 1, 1);
        texture.replace_pixels(vec![255, 0, 0, 255]).unwrap();
        let retained = first.ensure_gpu_texture_view(&texture).unwrap();
        texture.name = "unit.tga".to_owned();
        let again = first.ensure_gpu_texture_view(&texture).unwrap();
        assert!(Arc::ptr_eq(&retained, &again));
        let independent = second.ensure_gpu_texture_view(&texture).unwrap();
        assert!(!Arc::ptr_eq(&retained, &independent));
        drop(first);
        assert!(Arc::ptr_eq(
            &independent,
            &second.ensure_gpu_texture_view(&texture).unwrap()
        ));
        let gpu_texture = second.gpu_device.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: Some("owner-view-test"),
            size: wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let owner_view = gpu_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let wrapped = TextureClass::from_gpu_texture("owner-view", owner_view.clone()).unwrap();
        let cached = second.ensure_gpu_texture_view(&wrapped).unwrap();
        assert_eq!(*cached, owner_view);
        assert!(Arc::ptr_eq(&cached, &second.ensure_gpu_texture_view(&wrapped).unwrap()));
    }

    #[test]
    fn mesh_owned_lighting_overrides_only_the_selected_render_info() {
        let camera = Arc::new(CameraClass::new());
        let mut scene_info = RenderInfoClass::new(camera);
        scene_info.frame_count = 37;
        scene_info.set_lighting_environment(LightEnvironmentClass::new());

        let mut mesh = MeshClass::new();
        let selected = MeshRenderManager::render_info_for_mesh(&mesh, &scene_info);
        assert!(std::ptr::eq(selected.as_ref(), &scene_info));

        let mesh_environment = Arc::new(LightEnvironmentClass::new());
        mesh.set_lighting_environment(Some(Arc::clone(&mesh_environment)));
        let selected = MeshRenderManager::render_info_for_mesh(&mesh, &scene_info);

        assert_eq!(selected.frame_count, 37);
        assert!(selected.lighting.is_some());
        assert!(
            mesh.get_lighting_environment()
                .is_some_and(|environment| Arc::ptr_eq(environment, &mesh_environment)),
            "the MeshClass keeps ownership of the exact environment selected for this draw"
        );
    }

    #[test]
    fn utb_headless_body_mesh_paints_pixels() {
        // UTB diagnostic: replicate the live mesh-lane draw for a CC-like
        // multi-triangle body (default material pass, opaque routing) in a
        // 64x64 offscreen target. Painting here while the live game hides
        // bodies isolates the defect to Main's frame assembly; failing here
        // bisects inside the lane itself.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let Some(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
                apply_limit_buckets: false,
            }))
            .ok()
        else {
            return;
        };
        // STANDALONE DEVICE: #[cfg(test)] UTB headless probe, not on the game path.
        let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
                label: Some("utb-body-paint-test"),
                ..Default::default()
            }))
        else {
            return;
        };
        let gpu = Arc::new(GpuDevice::from_shared(Arc::new(device), Arc::new(queue)));
        let mut manager = MeshRenderManager::new(gpu.clone());
        manager.set_render_formats(
            wgpu::TextureFormat::Rgba8Unorm,
            Some(wgpu::TextureFormat::Depth32Float),
        );

        // 894-vertex body: 298 disjoint triangles over a 24x13-ish grid,
        // sized to fill the view the way the CC fills the tactical screen.
        let mut model = MeshModelClass::new("utb_body");
        let mut triangles: Vec<W3dTriangleStruct> = Vec::new();
        let mut verts: Vec<W3dVectorStruct> = Vec::new();
        let mut gx = 0u32;
        let mut gy = 0u32;
        while verts.len() + 3 <= 894 {
            let x0 = gx as f32 * 0.22 - 2.2;
            let y0 = gy as f32 * 0.22 - 1.5;
            for (dx, dy) in [(0.0, 0.0), (0.2, 0.0), (0.0, 0.2)] {
                verts.push(W3dVectorStruct {
                    x: x0 + dx,
                    y: y0 + dy,
                    z: 0.0,
                });
            }
            let base = verts.len() as u32 - 3;
            triangles.push(W3dTriangleStruct {
                vindex: [base, base + 1, base + 2],
                attributes: 0,
                normal: W3dVectorStruct {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                distance: 0.0,
            });
            gx += 1;
            if gx >= 20 {
                gx = 0;
                gy += 1;
            }
        }
        model.vertices = verts;
        model.triangles = triangles;
        model.vertex_count = model.vertices.len() as u32;
        model.index_count = (model.triangles.len() * 3) as u32;
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::new(model));
        mesh.transform = Mat4::IDENTITY;

        // Camera mirroring the forward pass: explicit view/projection,
        // positioned so the body fills the target.
        let mut camera = CameraClass::new();
        camera.set_clip_planes(0.1, 100.0);
        camera.set_view_matrix(Mat4::look_at_rh(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::ZERO,
            Vec3::Y,
        ));
        camera.set_projection_matrix(Mat4::perspective_rh(1.0, 1.0, 0.1, 100.0));
        let info = RenderInfoClass::new(Arc::new(camera));

        let mut arena =
            crate::rendering::frame_uniform_arena::FrameUniformArena::new(&gpu, 1 << 20);

        let color = gpu.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: Some("utb-body-color"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = gpu.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: Some("utb-body-depth"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder =
            gpu.wgpu_device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("utb-body-encoder"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("utb-body-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_viewport(0.0, 0.0, 64.0, 64.0, 0.0, 1.0);
            pass.set_scissor_rect(0, 0, 64, 64);
            manager
                .render_pass(&mut pass, &[Arc::new(mesh)], &[], &info, &mut arena)
                .expect("headless mesh render_pass must succeed");
        }
        gpu.queue().submit(Some(encoder.finish()));
        let _ = gpu.wgpu_device().poll(wgpu::PollType::wait_indefinitely());

        let bytes_per_row: u32 = (64u32 * 4).div_ceil(256) * 256;
        let readback = gpu.wgpu_device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("utb-body-readback"),
            size: bytes_per_row as u64 * 64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut copy = gpu
            .wgpu_device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("utb-body-copy"),
            });
        copy.copy_texture_to_buffer(
            color.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(64),
                },
            },
            wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue().submit(Some(copy.finish()));
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        let _ = gpu.wgpu_device().poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .expect("utb readback map")
            .expect("utb readback map ok");
        let data = slice.get_mapped_range().expect("buffer map");
        let mut painted = 0usize;
        for y in 0..64usize {
            for x in 0..64usize {
                let off = y * bytes_per_row as usize + x * 4;
                if data[off] > 8 || data[off + 1] > 8 || data[off + 2] > 8 {
                    painted += 1;
                }
            }
        }
        drop(data);
        readback.unmap();
        eprintln!("UTB headless body painted pixels = {painted}/4096");
        assert!(
            painted > 64,
            "headless body mesh must paint pixels, painted={painted}"
        );
    }
}

#[cfg(test)]
mod sorting_queue_isolation_tests {
    use super::*;

    pub(super) fn test_gpu() -> Option<Arc<GpuDevice>> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .ok()?;
        // STANDALONE DEVICE: #[cfg(test)] sorting-queue isolation probe, not on the game path.
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("sorting-queue-isolation-test"),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .ok()?;
        Some(Arc::new(GpuDevice::from_shared(Arc::new(device), Arc::new(queue))))
    }

    fn node(
        device: &wgpu::Device,
        pipeline: &Arc<wgpu::RenderPipeline>,
        z: f32,
    ) -> ww3d_gpu::SortingNode {
        ww3d_gpu::SortingNode {
            state: ww3d_gpu::SortingState {
                vertex_buffer: Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("sorting-isolation"),
                    size: 64,
                    usage: wgpu::BufferUsages::VERTEX,
                    mapped_at_creation: false,
                })),
                pipeline: Arc::clone(pipeline),
                bind_groups: Vec::new(),
                bind_group_offsets: Vec::new(),
            },
            geometry: ww3d_gpu::SortingGeometry {
                positions: Arc::from(vec![
                    glam::Vec3::new(0.0, 0.0, z),
                    glam::Vec3::new(1.0, 0.0, z),
                    glam::Vec3::new(0.0, 1.0, z),
                ]),
                skinned_positions: None,
                indices: Arc::from(vec![0, 1, 2]),
                index_range: 0..3,
                world_view: Mat4::IDENTITY,
            },
        }
    }

    fn position_pipeline(device: &wgpu::Device) -> Arc<wgpu::RenderPipeline> {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sorting-isolation"),
            source: wgpu::ShaderSource::Wgsl(
                "@vertex fn vs(@location(0) p: vec3<f32>) -> @builtin(position) vec4<f32> { return vec4<f32>(p, 1.0); }
                 @fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }"
                    .into(),
            ),
        });
        Arc::new(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sorting-isolation"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        }))
    }

    /// C++ `SortingRendererClass` is static; two Rust renderers in one
    /// process must not see or flush each other's sorted triangles.
    #[test]
    fn two_renderers_keep_independent_sorting_queues() {
        let Some(gpu) = test_gpu() else {
            return;
        };
        let device = gpu.wgpu_device();
        let mut first = MeshRenderManager::new(gpu.clone());
        let mut second = MeshRenderManager::new(gpu.clone());

        let pipeline = position_pipeline(device);
        first.sorting.insert_triangles(node(device, &pipeline, -5.0));
        first.sorting.insert_triangles(node(device, &pipeline, -9.0));
        second.sorting.insert_triangles(node(device, &pipeline, -1.0));
        assert_eq!(first.sorted_batch_count(), 2);
        assert_eq!(second.sorted_batch_count(), 1);

        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sorting-isolation-target"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sorting-isolation-flush"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            first.flush_sorted(&mut pass);
        }
        gpu.queue().submit([encoder.finish()]);

        assert_eq!(first.sorted_batch_count(), 0, "flush drains only its owner");
        assert_eq!(second.sorted_batch_count(), 1, "peer queue is untouched");
        second.discard_sorted();
        assert_eq!(second.sorted_batch_count(), 0);
    }

    #[test]
    fn skinned_mesh_submission_sorts_using_current_palette() {
        use crate::rendering::camera_system::CameraClass;

        let Some(gpu) = test_gpu() else {
            eprintln!("skipping posed sorting: no WGPU adapter");
            return;
        };
        let device = gpu.wgpu_device();
        let mut manager = MeshRenderManager::new(gpu.clone());
        manager.set_render_formats(wgpu::TextureFormat::Rgba8Unorm, Some(ww3d_gpu::SCENE_DEPTH_FORMAT));
        let runtime = Arc::new(crate::process_state::Renderer3dRuntime::new());
        StaticSortManager::set_sorting_enabled(&runtime, true);
        manager.renderer_3d = Some(runtime);

        let mut model = MeshModelClass::new("posed_sorting");
        model.vertices = [
            (-4.0, -4.0, -2.0), (4.0, -4.0, -2.0), (0.0, 4.0, -2.0),
            (-4.0, -4.0, -4.0), (4.0, -4.0, -4.0), (0.0, 4.0, -4.0),
        ].into_iter().map(|(x, y, z)| W3dVectorStruct { x, y, z }).collect();
        model.triangles = [[0, 1, 2], [3, 4, 5]].into_iter().map(|vindex| W3dTriangleStruct {
            vindex,
            attributes: 0,
            normal: W3dVectorStruct { x: 0.0, y: 0.0, z: 1.0 },
            distance: 0.0,
        }).collect();
        model.vertex_count = 6;
        model.index_count = 6;
        model.set_vertex_bone_links(vec![0, 0, 0, 1, 1, 1]);
        model.set_flag(MeshGeometryClass::SORT, true);
        let mut material = VertexMaterialClass::new("unlit");
        material.diffuse = Vec3::ONE;
        material.specular = Vec3::ZERO;
        // Authored translucency leaves the static level at NONE, as required
        // by dx8renderer.cpp Register_Mesh_Type for per-triangle sorting.
        // Presentation opacity instead assigns an instance static-sort bin.
        material.opacity = 0.5;
        let mut material_pass = MaterialPassClass::new();
        material_pass.shader = crate::rendering::shader_system::shader::ShaderClass::get_alpha_shader();
        material_pass.vertex_material = Some(Arc::new(material));
        material_pass.diffuse_vertex_colors = Some(vec![
            glam::Vec4::new(1.0, 0.0, 0.0, 1.0); 3
        ].into_iter().chain(vec![
            glam::Vec4::new(0.0, 0.0, 1.0, 1.0); 3
        ]).collect());
        model.material_passes.push(material_pass);
        let model = Arc::new(model);

        let mut camera = CameraClass::new();
        camera.set_view_matrix(Mat4::IDENTITY);
        camera.set_projection_matrix(Mat4::orthographic_rh(-5.0, 5.0, -5.0, 5.0, 0.1, 100.0));
        let mut info = RenderInfoClass::new(Arc::new(camera));
        info.override_flags = RenderInfoOverrideFlags::FORCE_TWO_SIDED;
        let mut arena = crate::rendering::frame_uniform_arena::FrameUniformArena::new(&gpu, 1 << 20);
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("posed-sorting-target"),
            size: wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("posed-sorting-depth"),
            size: wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: ww3d_gpu::SCENE_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());

        let mut pixels = Vec::new();
        for bone in [
            Mat4::IDENTITY,
            Mat4::from_translation(Vec3::new(0.0, 0.0, -10.0)),
        ] {
            arena.reset();
            manager.begin_frame_caches();
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::clone(&model));
            mesh.set_bone_palette_slice(&[bone, Mat4::IDENTITY]);
            assert_eq!(mesh.get_sort_level(), SORT_LEVEL_NONE);
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("posed-sorting-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                    multiview_mask: None,
                });
                manager.render_pass(&mut pass, &[], &[Arc::new(mesh)], &info, &mut arena)
                    .expect("skinned mesh submission");
                assert_eq!(manager.sorted_batch_count(), 1, "posed mesh must reach triangle sorting");
                manager.flush_sorted(&mut pass);
                assert_eq!(manager.sorted_batch_count(), 0);
            }
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("posed-sorting-readback"),
                size: 256 * 8,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                target.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(8),
                    },
                },
                wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
            );
            gpu.queue().submit([encoder.finish()]);
            let slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            rx.recv().expect("readback callback").expect("readback mapping");
            let data = slice.get_mapped_range().expect("mapped readback");
            let offset = 4 * 256 + 4 * 4;
            pixels.push([data[offset], data[offset + 1], data[offset + 2]]);
            drop(data);
            readback.unmap();
        }
        eprintln!("posed sorting pixels: {pixels:?}");
        // The nearer triangle is composited last: red before posing, blue after.
        assert!(pixels[0][0] > pixels[0][2].saturating_add(20) && pixels[0][2] > 20, "{:?}", pixels);
        assert!(pixels[1][2] > pixels[1][0].saturating_add(20) && pixels[1][0] > 20, "{:?}", pixels);
    }
}

#[cfg(test)]
mod bind_cache_reuse_tests {
    use super::*;
    use crate::rendering::camera_system::CameraClass;

    /// R5: a mesh drawn again on the next frame reuses its texture-stage and
    /// vertex-color bind groups; only arena-backed camera/UV groups are
    /// rebuilt (once per pipeline and frame, not once per draw).
    #[test]
    fn second_frame_reuses_static_bind_groups() {
        let Some(gpu) = super::sorting_queue_isolation_tests::test_gpu() else {
            return;
        };
        let mut manager = MeshRenderManager::new(gpu.clone());
        manager.set_render_formats(
            wgpu::TextureFormat::Rgba8Unorm,
            Some(wgpu::TextureFormat::Depth32Float),
        );
        let mut model = MeshModelClass::new("bind_cache_triangle");
        model.vertices = vec![
            W3dVectorStruct { x: -1.0, y: -1.0, z: 0.0 },
            W3dVectorStruct { x: 1.0, y: -1.0, z: 0.0 },
            W3dVectorStruct { x: 0.0, y: 1.0, z: 0.0 },
        ];
        model.triangles = vec![W3dTriangleStruct {
            vindex: [0, 1, 2],
            attributes: 0,
            normal: W3dVectorStruct { x: 0.0, y: 0.0, z: 1.0 },
            distance: 0.0,
        }];
        model.vertex_count = 3;
        model.index_count = 3;
        let model = Arc::new(model);
        let meshes: Vec<Arc<MeshClass>> = (0..3)
            .map(|_| {
                let mut mesh = MeshClass::new();
                mesh.model = Some(Arc::clone(&model));
                mesh.transform = Mat4::IDENTITY;
                Arc::new(mesh)
            })
            .collect();
        let mut camera = CameraClass::new();
        camera.set_view_matrix(Mat4::look_at_rh(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y));
        camera.set_projection_matrix(Mat4::perspective_rh(1.0, 1.0, 0.1, 100.0));
        let info = RenderInfoClass::new(Arc::new(camera));
        let mut arena = crate::rendering::frame_uniform_arena::FrameUniformArena::new(&gpu, 1 << 20);
        let target = gpu.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: Some("bind-cache-target"),
            size: wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = gpu.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: Some("bind-cache-depth"),
            size: wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let mut frame_stats = Vec::new();
        for _ in 0..2 {
            arena.reset();
            manager.begin_frame_caches();
            let mut encoder = gpu
                .wgpu_device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bind-cache-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                    multiview_mask: None,
                });
                manager
                    .render_pass(&mut pass, &meshes, &[], &info, &mut arena)
                    .expect("mesh draw");
            }
            gpu.queue().submit([encoder.finish()]);
            frame_stats.push(manager.bind_cache_stats());
        }
        let (first, second) = (frame_stats[0], frame_stats[1]);
        let lookups_per_draw = 3;
        assert_eq!(first.hits + first.misses, 3 * lookups_per_draw);
        // Frame 1 creates each distinct group once; the 2nd and 3rd draws hit.
        assert_eq!(first.misses, lookups_per_draw);
        // Frame 2 reuses every dynamic-offset camera/UV and texture bind group.
        assert_eq!(second.misses, 0, "{second:?}");
        assert_eq!(second.hits, 3 * lookups_per_draw);
    }

    /// R5: skinned meshes reuse their group-2 whole-page bone storage +
    /// dynamic-offset UV bind group on frame 2+ with zero misses.
    #[test]
    fn repeated_pose_addresses_share_storage_but_not_instance_transforms() {
        let mut records = Vec::new();
        let meshes: Vec<_> = (0..128).map(|i| {
            let mut mesh = MeshClass::new();
            mesh.transform = Mat4::from_translation(Vec3::X * i as f32);
            mesh.set_bone_palette(vec![Mat4::from_translation(Vec3::Y * (i % 3) as f32)]);
            Arc::new(mesh)
        }).collect();
        pack_skin_instances(&meshes, &mut records);
        assert_eq!(records.len(), 2 * 128 + 3);
        for (i, mesh) in meshes.iter().enumerate() {
            assert_eq!(records[2 * i], mesh.transform);
            let offset = records[2 * i + 1].w_axis.w as usize;
            assert_eq!(records[offset], mesh.bone_palette_view().unwrap().matrices[0]);
        }
    }

    #[test]
    fn second_frame_reuses_skinned_bind_groups() {
        let Some(gpu) = super::sorting_queue_isolation_tests::test_gpu() else {
            return;
        };
        let mut manager = MeshRenderManager::new(gpu.clone());
        manager.set_render_formats(
            wgpu::TextureFormat::Rgba8Unorm,
            Some(wgpu::TextureFormat::Depth32Float),
        );
        let mut model = MeshModelClass::new("bind_cache_skinned_triangle");
        model.set_flag(crate::rendering::mesh_system::MeshGeometryClass::SKIN, true);
        model.vertices = vec![
            W3dVectorStruct { x: -1.0, y: -1.0, z: 0.0 },
            W3dVectorStruct { x: 1.0, y: -1.0, z: 0.0 },
            W3dVectorStruct { x: 0.0, y: 1.0, z: 0.0 },
        ];
        model.triangles = vec![W3dTriangleStruct {
            vindex: [0, 1, 2],
            attributes: 0,
            normal: W3dVectorStruct { x: 0.0, y: 0.0, z: 1.0 },
            distance: 0.0,
        }];
        model.vertex_influences = vec![
            crate::rendering::mesh_system::W3dVertInfStruct {
                bone_idx: 1,
                pad: [0; 6],
            };
            3
        ];
        model.vertex_count = 3;
        model.index_count = 3;
        let model = Arc::new(model);
        let mut meshes: Vec<Arc<MeshClass>> = (0..3)
            .map(|i| {
                let mut mesh = MeshClass::new();
                mesh.model = Some(Arc::clone(&model));
                mesh.transform = Mat4::from_translation(Vec3::new(i as f32, 0.0, 0.0));
                mesh.set_bone_palette(vec![
                    Mat4::IDENTITY,
                    Mat4::from_translation(Vec3::new(0.0, i as f32 * 0.25, 0.0)),
                ]);
                Arc::new(mesh)
            })
            .collect();
        let mut camera = CameraClass::new();
        camera.set_view_matrix(Mat4::look_at_rh(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y));
        camera.set_projection_matrix(Mat4::perspective_rh(1.0, 1.0, 0.1, 100.0));
        let info = RenderInfoClass::new(Arc::new(camera));
        let mut arena = crate::rendering::frame_uniform_arena::FrameUniformArena::new(&gpu, 1 << 20);
        let target = gpu.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: Some("bind-cache-skinned-target"),
            size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = gpu.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: Some("bind-cache-skinned-depth"),
            size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let mut frame_stats = Vec::new();
        let mut images = Vec::new();
        for frame in 0..5 {
            if frame == 4 {
                for (i, mesh) in meshes.iter_mut().enumerate() {
                    let mesh = Arc::make_mut(mesh);
                    mesh.set_lighting_environment(None);
                    mesh.set_presentation_opacity(0.25 * (i + 1) as f32);
                }
            }
            if frame == 3 {
                // One independently lit soldier must split the run on both sides.
                let mut light = LightEnvironmentClass::new();
                light.ambient = Vec3::splat(0.6);
                Arc::make_mut(&mut meshes[1]).set_lighting_environment(Some(Arc::new(light)));
            }
            manager.reset_stats();
            arena.reset();
            manager.begin_frame_caches();
            let mut encoder = gpu
                .wgpu_device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bind-cache-skinned-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                    multiview_mask: None,
                });
                // Unfaded meshes in the blended queue provide individual
                // reference draws. Frame four exercises actual fading.
                if frame == 2 || frame == 4 {
                    manager.render_pass(&mut pass, &[], &meshes, &info, &mut arena).unwrap();
                } else {
                    manager.render_pass(&mut pass, &meshes, &[], &info, &mut arena).unwrap();
                }
                assert_eq!(manager.stats.draw_calls, if matches!(frame, 2 | 3) { 3 } else { 1 });
                assert_eq!(manager.stats.triangles_rendered, 3);
            }
            arena.flush(&gpu);
            let readback = gpu.wgpu_device().create_buffer(&wgpu::BufferDescriptor {
                label: Some("material-draw-readback"),
                size: 256 * 64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                depth.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(64),
                    },
                },
                depth.size(),
            );
            gpu.queue().submit(Some(encoder.finish()));
            let slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
            gpu.wgpu_device()
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            rx.recv().unwrap().unwrap();
            let data = slice.get_mapped_range().unwrap();
            images.push(data.to_vec());
            drop(data);
            readback.unmap();
            frame_stats.push(manager.bind_cache_stats());
        }
        assert!(images[0].chunks_exact(4).any(|d| d != 1f32.to_ne_bytes()));
        assert!(images[4].chunks_exact(4).all(|d| d == 1f32.to_ne_bytes()));
        assert!(images[0] == images[1], "cached bindings changed the depth image");
        assert!(images[0] == images[2], "instanced and individual depths differ");
        let (first, second) = (frame_stats[0], frame_stats[1]);
        let lookups_per_draw = 3;
        assert_eq!(first.hits + first.misses, lookups_per_draw);
        assert_eq!(first.misses, lookups_per_draw);
        assert_eq!(second.misses, 0, "{second:?}");
        assert_eq!(second.hits, lookups_per_draw);
    }
}

/// Direction the first enabled directional light travels (C++ volumetric
/// shadows use `TheGlobalData->m_terrainLightPos[0]`, the sun).
fn sun_direction(render_info: &RenderInfoClass) -> glam::Vec3 {
    render_info
        .lighting
        .as_ref()
        .and_then(|environment| {
            environment.lights.iter().find(|light| {
                light.enabled
                    && light.light_type == crate::rendering::lighting_system::LightType::Directional
                    && light.direction.length_squared() > 1e-6
            })
        })
        .map(|light| light.direction)
        .unwrap_or(glam::Vec3::new(0.35, -0.85, 0.35))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod model_retirement_tests {
    use super::*;
    use crate::rendering::camera_system::CameraClass;
    use std::sync::Weak;

    struct ModelResources {
        model: Weak<MeshModelClass>,
        prepared: Weak<PreparedMeshModel>,
        vertices: Weak<wgpu::Buffer>,
        indices: Weak<wgpu::Buffer>,
        positions: Weak<[Vec3]>,
        cpu_indices: Weak<[u32]>,
        material: Weak<VertexMaterialClass>,
    }

    impl ModelResources {
        fn observe(renderer: &crate::Renderer, mesh: &MeshClass) -> Self {
            let model = mesh.model.as_ref().unwrap();
            let key = Arc::as_ptr(model) as usize;
            let (owner, prepared) = &renderer.mesh_render_manager.preparedmodels[&key];
            assert!(Weak::ptr_eq(owner, &Arc::downgrade(model)));
            assert!(Weak::ptr_eq(
                &renderer.registered_mesh_models[&key],
                owner,
            ));
            Self {
                model: Arc::downgrade(model),
                prepared: Arc::downgrade(prepared),
                vertices: Arc::downgrade(&prepared.vertex_buffer),
                indices: Arc::downgrade(prepared.index_buffer.as_ref().unwrap()),
                positions: Arc::downgrade(&prepared.positions),
                cpu_indices: Arc::downgrade(&prepared.indices),
                material: Arc::downgrade(
                    prepared.material_passes[0].vertex_material.as_ref().unwrap(),
                ),
            }
        }

        fn assert_retired(&self) {
            assert!(self.model.upgrade().is_none(), "registry retained the source model");
            assert!(self.prepared.upgrade().is_none(), "prepared GPU cache retained the model");
            assert!(self.vertices.upgrade().is_none(), "vertex buffer still owned");
            assert!(self.indices.upgrade().is_none(), "index buffer still owned");
            assert!(self.positions.upgrade().is_none(), "prepared positions still owned");
            assert!(self.cpu_indices.upgrade().is_none(), "prepared indices still owned");
            assert!(self.material.upgrade().is_none(), "prepared material still owned");
        }
    }

    fn triangle(color: glam::Vec4) -> Arc<MeshClass> {
        // Rebuilt point groups retain a name but allocate independent models:
        // pointgr.rs set_arrays → ensure_mesh → build_render_mesh → queue_mesh.
        let mut model = MeshModelClass::new("rebuilt-point-group");
        model.vertices = [(-2.0, -2.0), (2.0, -2.0), (0.0, 2.0)]
            .into_iter()
            .map(|(x, y)| W3dVectorStruct { x, y, z: 0.0 })
            .collect();
        model.triangles.push(W3dTriangleStruct {
            vindex: [0, 1, 2],
            attributes: 0,
            normal: W3dVectorStruct { x: 0.0, y: 0.0, z: 1.0 },
            distance: 0.0,
        });
        model.vertex_count = 3;
        model.index_count = 3;
        let mut material = VertexMaterialClass::new("retired-material");
        material.use_lighting = false;
        let mut pass = MaterialPassClass::new();
        pass.vertex_material = Some(Arc::new(material));
        pass.diffuse_vertex_colors = Some(vec![color; 3]);
        model.material_passes.push(pass);
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::new(model));
        Arc::new(mesh)
    }

    #[test]
    fn renderer_retires_rebuilt_models_and_preserves_live_gpu_resources() {
        let mut engine = ww3d_engine::Engine::new_headless_blocking(ww3d_engine::EngineConfig {
            width: 8,
            height: 8,
            color_format: Some(wgpu::TextureFormat::Rgba8Unorm),
            ..Default::default()
        })
        .expect("model retirement regression requires a GPU adapter");
        let gpu = engine.gpu_device();
        let mut renderer = crate::Renderer::new(Arc::clone(&gpu));
        renderer.mesh_render_manager.set_render_formats(engine.color_format(), engine.depth_format());
        let mut camera = CameraClass::new();
        camera.set_view_matrix(Mat4::look_at_rh(
            Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y,
        ));
        camera.set_projection_matrix(Mat4::perspective_rh(1.0, 1.0, 0.1, 100.0));
        let mut info = RenderInfoClass::new(Arc::new(camera));
        info.override_flags = RenderInfoOverrideFlags::FORCE_TWO_SIDED;
        let readback = gpu.wgpu_device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("model-retirement-readback"),
            size: 256 * 8,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut draw = |renderer: &mut crate::Renderer| -> [u8; 4] {
            let mut frame = engine.begin_render().unwrap();
            renderer.render_frame(&mut frame, Some(wgpu::Color::BLACK), Some(&info)).unwrap();
            assert_eq!(renderer.mesh_stats().draw_calls, 1);
            let (target, encoder) = frame.color_texture_and_encoder();
            encoder.copy_texture_to_buffer(
                target.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(8),
                    },
                },
                wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
            );
            engine.end_render(frame).unwrap();
            let slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                tx.send(result).unwrap();
            });
            gpu.wgpu_device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
            rx.recv().unwrap().unwrap();
            let data = slice.get_mapped_range().unwrap();
            let pixel = data[4 * 256 + 4 * 4..4 * 256 + 4 * 4 + 4].try_into().unwrap();
            drop(data);
            readback.unmap();
            pixel
        };

        let live = triangle(glam::Vec4::new(1.0, 0.0, 0.0, 1.0));
        renderer.begin_frame().unwrap();
        renderer.queue_mesh(Arc::clone(&live)).unwrap();
        let live_resources = ModelResources::observe(&renderer, &live);
        let red = draw(&mut renderer);
        assert!(red[0] > 128 && red[2] < 8, "live mesh must render red: {red:?}");

        let mut previous: Option<ModelResources> = None;
        for _ in 0..64 {
            renderer.begin_frame().unwrap();
            if let Some(retired) = previous.take() {
                retired.assert_retired();
            }
            // The idle, caller-owned model must remain registered and prepared.
            assert_eq!(renderer.registered_mesh_models.len(), 1);
            assert_eq!(renderer.mesh_render_manager.preparedmodels.len(), 1);
            let retained = ModelResources::observe(&renderer, &live);
            assert!(Weak::ptr_eq(&retained.prepared, &live_resources.prepared));
            assert!(Weak::ptr_eq(&retained.vertices, &live_resources.vertices));

            let rebuilt = triangle(glam::Vec4::new(0.0, 0.0, 1.0, 1.0));
            renderer.queue_mesh(Arc::clone(&rebuilt)).unwrap();
            previous = Some(ModelResources::observe(&renderer, &rebuilt));
            assert_eq!(renderer.registered_mesh_models.len(), 2);
            assert_eq!(renderer.mesh_render_manager.preparedmodels.len(), 2);
            let blue = draw(&mut renderer);
            assert!(blue[2] > 128 && blue[0] < 8, "new identity must render blue: {blue:?}");
            drop(rebuilt);
        }

        renderer.begin_frame().unwrap();
        previous.take().unwrap().assert_retired();
        renderer.queue_mesh(Arc::clone(&live)).unwrap();
        let retained = ModelResources::observe(&renderer, &live);
        assert!(Weak::ptr_eq(&retained.prepared, &live_resources.prepared));
        assert_eq!(renderer.registered_mesh_models.len(), 1);
        assert_eq!(renderer.mesh_render_manager.preparedmodels.len(), 1);
        assert_eq!(draw(&mut renderer), red, "live mesh must still render after retirement");
        drop(live);
        renderer.begin_frame().unwrap();
        live_resources.assert_retired();
        assert!(renderer.registered_mesh_models.is_empty());
        assert!(renderer.mesh_render_manager.preparedmodels.is_empty());
    }
}
