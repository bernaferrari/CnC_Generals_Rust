//! Mesh rendering coordinator (`MeshRenderManager`).
//!
//! Submodules:
//! - [`gpu_upload`]: prepared vertex/index GPU buffers, stone rounding, fallback
//!   textures, and lazy pass-texture upload/caching.
//! - [`material_binds`]: material/texture-stage/vertex-color/camera/shroud bind
//!   group helpers and warning deduplication.
//! - [`skin_batch`]: CPU `bone_palette` instanced runs and `gpu_anim_library`
//!   compute-sampled batch dispatch.
//! - [`draw_pass`]: pass resource state tracking, shadow volumes, sorted
//!   translucency enqueue, decals, FVF containers, and static-sort flushing.

mod draw_pass;
mod gpu_upload;
mod material_binds;
mod skin_batch;

#[cfg(test)]
mod tests;

pub use draw_pass::RenderPassResources;
pub use gpu_upload::PreparedMeshModel;
pub(crate) use gpu_upload::MISSING_TEXTURE_PIXEL;
pub(super) use gpu_upload::material_batch_index_data;

use self::gpu_upload::MeshFallbackTextures;
use self::material_binds::{drawable_additive_ambient, mesh_bone_palette, should_force_two_sided};
use super::shadow_cache::ShadowVolumeCache;
use super::{
    DX8FVFCategoryContainer, FrameUniformArena, MaterialBlendMode, MaterialPassClass, MeshClass,
    MeshModelClass, MeshRenderStats, RenderInfoClass, TextureClass, VertexFormat, W3dResult,
    WgpuMaterialBinds, WgpuPipelineManager, compute_stage_masks, material_properties,
};
use crate::rendering::projected_shroud::{
    FrozenProjectedShroudTexture, ProjectedShroudMaterialPassContract, ProjectedShroudProjection,
};
use crate::rendering::shader_system::shader::DepthMaskType;
use crate::rendering::wgpu_renderer::gpu_anim_library::GpuAnimLibrary;
use crate::rendering::wgpu_renderer::indirect_draw::IndirectDrawSystem;
use super::indirect_draw::{GpuIndirectDrawSystem, IndirectBatchDraw, IndirectFramePlan};
use crate::rendering::wgpu_renderer::wgpu_material_binds::{ModelGroupCache, SingleDynamicGroupCache};
use crate::rendering::wgpu_renderer::wgpu_pipeline_manager::{MESH_MODEL_GROUP, OcclusionMaskLayer, SkinLayout};
use glam::{Mat4, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use wgpu::util::DeviceExt;
use ww3d_gpu::device::GpuDevice;

/// C++ `WW3DAssetManager::Get_Texture` parity (`W3DAssetManager.cpp:127-225`):
/// resolves a W3D pass-texture name to a hydrated `TextureClass`. Native
/// resolvers remain shareable; browser resolvers may capture the owning device
/// and queue without asserting `Send + Sync`.
#[cfg(not(target_arch = "wasm32"))]
pub type MeshPassTextureProvider = Box<dyn Fn(&str) -> Option<TextureClass> + Send + Sync>;
#[cfg(target_arch = "wasm32")]
pub type MeshPassTextureProvider = Box<dyn Fn(&str) -> Option<TextureClass>>;

struct ProjectedShroudTextureGroup {
    pipeline: Arc<wgpu::RenderPipeline>,
    bind_group: Arc<wgpu::BindGroup>,
}

/// Per-instance WGPU mesh renderer owning prepared models, texture/bind caches,
/// shadow volume state, and the instance's sorted-translucency queue.
pub struct MeshRenderManager {
    pub(super) gpu_device: Arc<GpuDevice>,
    pub renderer_3d: Option<Arc<crate::process_state::Renderer3dState>>,
    // Weak owners pin allocation identity, not model lifetime; retired next frame.
    preparedmodels: HashMap<usize, (Weak<MeshModelClass>, Arc<PreparedMeshModel>)>,
    /// Lazily uploaded CPU-only pass-texture views keyed by lowercased name.
    gpu_texture_views: HashMap<String, Arc<wgpu::TextureView>>,
    // Weak owners distinguish same-name textures without extending world lifetime.
    owned_texture_views: HashMap<usize, (Weak<TextureClass>, Arc<wgpu::TextureView>)>,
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
    cascade_placeholder: crate::rendering::shadow_system::live_cascade_shadow::LiveCascadeShadowMap,
    model_groups: ModelGroupCache,
    skinned_groups: ModelGroupCache,
    dynamic_uniform_groups: SingleDynamicGroupCache,
    gpu_anim_library: Option<GpuAnimLibrary>,
    indirect_draw: Option<IndirectDrawSystem>,
    /// GPU frustum culling + indirect draw system for rigid single-pass
    /// opaque batches (persistent grow-only buffers).
    gpu_indirect: Option<GpuIndirectDrawSystem>,
    /// Cached indirect group-2 bind groups keyed by pipeline/arena page and
    /// the persistent visible-instance buffer (zero per-frame creation once warm).
    indirect_groups: ModelGroupCache,
    /// This frame's indirect plan, built before the scene pass opens.
    indirect_plan: Option<IndirectFramePlan>,
    /// Permanent two-mat4 identity storage bound as `instances` for rigid
    /// draws that are not instanced, keeping bind groups cacheable.
    rigid_dummy_instances: Option<Arc<wgpu::Buffer>>,
    shadow_volumes: Option<super::shadow_volume::ShadowVolumeRenderer>,
    shadow_cache: Option<ShadowVolumeCache>,
    soft_shadows: Option<super::soft_shadow::SoftShadowResolve>,
    shadow_color_argb: Option<u32>,
    last_shadow_volume_quads: u32,
    projected_shroud: Option<FrozenProjectedShroudTexture>,
    /// Group 3 binds only the installed sampler/view; rigid and skinned keep private layouts.
    projected_shroud_texture_groups: [Option<ProjectedShroudTextureGroup>; 2],
    fallback_bind_warnings: HashMap<(String, &'static str), ()>,
    texture_lookup_key: String,
    bind_cache: super::bind_cache::MeshBindCache,
    /// This renderer's sorted-translucency queue (C++ `SortingRendererClass`).
    sorting: ww3d_gpu::SortingRenderer,
}

impl MeshRenderManager {
    pub fn new(gpu_device: Arc<GpuDevice>) -> Self {
        let pipeline_mgr = WgpuPipelineManager::new(gpu_device.clone());
        let device = gpu_device.wgpu_device();
        let fallback_textures = Self::create_fallback_textures(device, gpu_device.queue());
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
        let empty_storage = |label| {
            Arc::new(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(&[0.0f32; 4]),
                usage: wgpu::BufferUsages::STORAGE,
            }))
        };
        let empty_vertex_color_buffer = empty_storage("MeshManager Empty Vertex Color Buffer");
        let empty_illumination_buffer = empty_storage("MeshManager Empty Illumination Buffer");
        // This path draws decal and stencil shadows. Keep the four array
        // bindings valid without allocating an unused full depth atlas.
        let cascade_placeholder =
            crate::rendering::shadow_system::live_cascade_shadow::LiveCascadeShadowMap::dummy(device);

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
            cascade_placeholder,
            model_groups: Default::default(),
            skinned_groups: Default::default(),
            dynamic_uniform_groups: Default::default(),
            gpu_anim_library: None,
            indirect_draw: None,
            gpu_indirect: Some(GpuIndirectDrawSystem::new()),
            indirect_groups: Default::default(),
            indirect_plan: None,
            rigid_dummy_instances: None,
            shadow_volumes: None,
            shadow_cache: None,
            soft_shadows: None,
            shadow_color_argb: None,
            last_shadow_volume_quads: 0,
            projected_shroud: None,
            projected_shroud_texture_groups: [None, None],
        }
    }

    /// Set the map-authored ARGB shadow color (`WorldHeightMap.cpp:822-827`).
    pub fn set_shadow_color_argb(&mut self, argb: u32) {
        self.shadow_color_argb = Some(argb);
        if let Some(volumes) = self.shadow_volumes.as_mut() {
            volumes.set_shadow_color_argb(argb);
        }
    }

    pub fn set_projected_shroud(&mut self, projected_shroud: Option<FrozenProjectedShroudTexture>) {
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
    pub fn projected_shroud_projection(&self) -> Option<ProjectedShroudProjection> {
        self.projected_shroud.as_ref().map(|binding| binding.projection())
    }

    pub fn ensure_model(&mut self, model: &Arc<MeshModelClass>) -> W3dResult<()> {
        self.prepare_model(model).map(|_| ())
    }

    /// Install the host's archive-backed pass-texture resolver (C++
    /// `WW3DAssetManager::Get_Texture` parity).
    pub fn set_pass_texture_provider(&mut self, provider: MeshPassTextureProvider) {
        self.pass_texture_provider = Some(provider);
    }

    /// Retire dead models and expired arena-backed groups at frame start
    /// (C++ `meshmdl.cpp:68-74`, `dx8renderer.cpp:1997-2008`).
    pub fn begin_frame_caches(&mut self) {
        if let Some(runtime) = self.renderer_3d.as_deref() {
            self.mesh_filter = crate::config::get(runtime);
        }
        self.preparedmodels.retain(|_, (owner, _)| owner.strong_count() != 0);
        self.model_groups.retain(|_, group| group.pages_alive());
        self.skinned_groups.retain(|_, group| group.pages_alive());
        self.indirect_groups.retain(|_, group| group.pages_alive());
        self.dynamic_uniform_groups.retain(|_, group| group.page_alive());
        if let Some(lib) = self.gpu_anim_library.as_mut() {
            lib.prune_bind_groups();
        }
        if let Some(cache) = self.shadow_cache.as_mut() {
            cache.begin_frame(Vec3::ZERO);
        }
        self.bind_cache.begin_frame();
        self.bind_cache.begin_pass();
        self.sorting.begin_frame();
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

    /// Pre-compile the canonical combat mesh pipelines plus the lazy shadow
    /// and indirect-culling pipelines so no material first visible mid-combat
    /// pays a synchronous driver compile. Called once from
    /// `WgpuMainRenderer::from_engine` after the render formats are known;
    /// bare managers in unit tests skip it and stay instant.
    pub fn prewarm_pipelines(&mut self) {
        let compiled = self
            .pipeline_mgr
            .prewarm_combat_pipelines(self.color_format, self.depth_format);
        let device = self.gpu_device.wgpu_device();
        if let Some(indirect) = self.gpu_indirect.as_mut() {
            indirect.prewarm(device);
        }
        if let Some(depth_format) = self.depth_format {
            let color_format = self.color_format;
            let shadow_color = self.shadow_color_argb;
            self.shadow_volumes.get_or_insert_with(|| {
                let mut renderer = super::shadow_volume::ShadowVolumeRenderer::new(
                    device,
                    color_format,
                    depth_format,
                );
                if let Some(argb) = shadow_color {
                    renderer.set_shadow_color_argb(argb);
                }
                renderer
            });
            self.soft_shadows.get_or_insert_with(|| {
                super::soft_shadow::SoftShadowResolve::new(device, color_format, depth_format)
            });
        }
        log::info!(
            "mesh pipeline prewarm complete: {compiled} pipelines cached ({} driver compiles)",
            self.pipeline_mgr.compiled_count(),
        );
    }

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

    /// True when a mesh can join an instanced indirect opaque batch:
    /// single opaque material pass, indexed geometry, no per-instance
    /// material state the batch cannot carry.
    fn indirect_eligible(
        &self,
        mesh: &MeshClass,
        model: &Arc<MeshModelClass>,
        first: &MeshClass,
    ) -> bool {
        if mesh.is_decal_instance
            || mesh.presentation_opacity() < 0.999
            || mesh.construction_front.is_some()
            || mesh.uv_offset_override().is_some()
            || (mesh.projected_shroud_eligible() && self.projected_shroud.is_some())
            || !mesh.model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model))
            || mesh.get_sort_level() != first.get_sort_level()
            || (model.is_skinned() && mesh.palette_matrices().len() != first.palette_matrices().len())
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

    /// Build batches in opaque draw order. Rigid and skinned meshes share
    /// one buffer. When a dense batch needs terrain depth, defer only its
    /// GPU dispatch until the ground has been recorded.
    pub fn prepare_indirect_frame(
        &mut self,
        opaque: &[Arc<MeshClass>],
        view_proj: &Mat4,
        viewport: [f32; 4],
        encoder: &mut wgpu::CommandEncoder,
        has_ground: bool,
    ) {
        self.indirect_plan = None;
        if std::env::var_os("GENERALS_NO_INDIRECT").is_some() {
            return;
        }
        let Some(indirect) = self.gpu_indirect.as_mut() else { return };
        // If a frame is abandoned before encoding, the mirror is dropped
        // with it. The next plan then repopulates every GPU row.
        let mut plan = indirect.begin_plan(viewport);
        let supports_lod = self.gpu_device.wgpu_device().features()
            .contains(wgpu::Features::INDIRECT_FIRST_INSTANCE);
        let mut frame_lag = None;
        let mut poses = skin_batch::PoseTable::default();
        // The same uploaded pose can originate from many different actors.
        // Only reuse its bounds on the same geometry. GPU clips still use
        // the exact CPU sample for culling, including the sample length.
        #[derive(PartialEq, Eq, Hash)]
        enum BoundsPose {
            Uploaded(usize),
            Sample(*const Mat4, usize),
        }
        let mut pose_bounds = HashMap::new();
        let mut clip_offsets = HashMap::new();
        if let Some(indirect) = &self.gpu_indirect {
            for clip in indirect.live_clips() {
                plan.clip_matrices += clip.len();
                clip_offsets.insert(Arc::as_ptr(&clip), plan.clip_matrices);
                plan.clips.push(clip);
            }
        }
        let skin_enabled = !cfg!(debug_assertions) || std::env::var_os("GENERALS_NO_SKIN_BATCH").is_none();
        let mut out_base = 0u32;
        let mut i = 0usize;
        while i < opaque.len() {
            let first = opaque[i].as_ref();
            let Some(model) = first.model.as_ref() else {
                i += 1;
                continue;
            };
            let Some(next) = opaque.get(i + 1) else { break };
            if !next.model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model))
                || (model.is_skinned() && (!skin_enabled || !(1..=256).contains(&first.palette_matrices().len())))
                || self.renderer_3d.as_ref().is_some_and(|r|
                    DX8FVFCategoryContainer::sorting_for_mesh(r, model.flags, first.get_sort_level()))
                || !self.indirect_eligible(first, model, first)
                || !self.indirect_eligible(next, model, first)
            {
                i += 1;
                continue;
            }
            let Ok(prepared) = self.prepare_model(model) else {
                i += 1;
                continue;
            };
            if prepared.material_passes.len() != 1
                || prepared.material_passes[0].shader.blend_mode() != MaterialBlendMode::Opaque
                || prepared.is_skinned != model.is_skinned()
                || prepared.index_count == 0
                || prepared.rounded_stone.is_some()
                || prepared.pass_index_ranges.is_empty()
            {
                // Geometry and passes belong to the shared model. Reject its
                // entire span here without removing any direct draws.
                i += 2;
                while i < opaque.len() && opaque[i].model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model)) {
                    i += 1;
                }
                continue;
            }
            let run = 2 + opaque[i + 2..].iter().take(1022)
                .take_while(|mesh| self.indirect_eligible(mesh, model, first)).count();
            let batch_index = plan.args.len() as u32;
            let (first_index, index_count) = prepared.pass_index_ranges[0];
            plan.args.push(super::indirect_draw::DrawIndexedIndirectArgs {
                index_count,
                instance_count: 0,
                first_index,
                base_vertex: 0,
                first_instance: 0,
            });
            // Two dense spans share the material, geometry binding and pose tail.
            // Reserve a full run for each so no visibility prefix sum is needed.
            let mut far_start = 0;
            if supports_lod && let Some((first_index, index_count)) = prepared.distant_range {
                far_start = run as u32;
                plan.args.push(super::indirect_draw::DrawIndexedIndirectArgs {
                    index_count,
                    instance_count: 0,
                    first_index,
                    base_vertex: 0,
                    first_instance: far_start,
                });
            }
            let indirect_byte_offset = batch_index as u64
                * std::mem::size_of::<super::indirect_draw::DrawIndexedIndirectArgs>() as u64;
            let skinned = prepared.is_skinned;
            let bone_count = if skinned { first.palette_matrices().len() } else { 0 };
            for mesh in &opaque[i..i + run] {
                let mut world = mesh.transform;
                let mut normal = mesh.instance_normal_header();
                let mut flags = 0;
                let local_sphere = if skinned {
                    let pose = mesh.palette_matrices();
                    let bounds_pose = if let Some(frame) = &mesh.raw_skin && world.x_axis.w == 0. {
                        let offset = clip_offsets.entry(Arc::as_ptr(&frame.clip)).or_insert_with(|| {
                            plan.clip_matrices += frame.clip.len();
                            plan.clips.push(Arc::clone(&frame.clip));
                            plan.clip_matrices
                        });
                        // Affine last row is restored before any matrix arithmetic.
                        world.x_axis.w = frame.phase;
                        normal.w_axis.w = *offset as f32;
                        flags |= (bone_count as u32) << 2;
                        BoundsPose::Sample(pose.as_ptr(), pose.len())
                    } else {
                        let offset = poses.intern(&mut plan.palettes, pose, usize::MAX)
                            .expect("unbounded pose table");
                        normal.w_axis.w = offset as f32;
                        BoundsPose::Uploaded(offset)
                    };
                    flags |= 2;
                    *pose_bounds.entry((Arc::as_ptr(model), bounds_pose))
                        .or_insert_with(|| prepared.bounds.sphere(pose))
                } else {
                    prepared.bounds.sphere(&[])
                };
                if let Some((end, delta, lag)) = mesh.rigid_motion
                    && *frame_lag.get_or_insert(lag) == lag
                {
                    // Preserve the pose index in W while interpolating XYZ.
                    world.w_axis = end.extend(1.);
                    normal.w_axis = delta.extend(normal.w_axis.w);
                    flags |= 1;
                }
                plan.pack(super::indirect_draw::GpuInstanceInput {
                    world: world.to_cols_array_2d(),
                    normal_and_anim: normal.to_cols_array_2d(),
                    local_sphere,
                    batch_meta: [batch_index, out_base, flags, far_start],
                });
            }
            plan.by_first_mesh.insert(
                Arc::as_ptr(&opaque[i]) as usize,
                IndirectBatchDraw {
                    indirect_byte_offset,
                    split_lod: far_start != 0,
                    out_base_mat4: out_base,
                    input_count: run as u32,
                    skinned,
                    bone_count: bone_count as u16,
                },
            );
            out_base += 2 * (run as u32 + far_start);
            i += run;
        }
        plan.finish_packing();
        if plan.inputs.is_empty() {
            return;
        }
        plan.header_matrices = out_base as usize;
        if !plan.palettes.is_empty() || plan.clip_matrices != 0 {
            let matrices = out_base as usize + plan.palettes.len() + plan.clip_matrices;
            let limit = self.gpu_device.wgpu_device().limits().max_storage_buffer_binding_size as usize;
            if matrices.next_power_of_two() > (limit / 64).min(1 << 24) {
                return; // the bounded direct batches still render every mesh
            }
        }
        let Some(indirect) = self.gpu_indirect.as_mut() else { return };
        let lag = frame_lag.unwrap_or(0.);
        // Reading terrain depth on Apple GPUs forces a full tile store
        // and reload just to reject small occluded meshes. Frustum and
        // LOD compaction can run before terrain, preserving hardware depth.
        let dense = !cfg!(target_vendor = "apple") && has_ground
            && plan.inputs.len() >= 256
            && plan
                .inputs
                .iter()
                .map(|input| u64::from(plan.args[input.batch_meta[0] as usize].index_count))
                .sum::<u64>()
                >= 1_000_000;
        if dense {
            plan.after_ground = Some(lag);
        } else {
            indirect.record_cull_pass(
                &self.gpu_device,
                encoder,
                &plan,
                view_proj,
                lag,
                None,
            );
            indirect.finish_plan(&mut plan);
        }
        self.indirect_plan = Some(plan);
    }

    pub(crate) fn finish_ground_cull(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
        camera: &crate::rendering::camera_system::CameraClass,
        load: bool,
    ) {
        let Some(plan) = self.indirect_plan.as_mut() else { return };
        let Some(lag) = plan.after_ground.take() else { return };
        let Some(indirect) = self.gpu_indirect.as_mut() else { return };
        let depth = frame.depth_view_arc().filter(|view| {
            let texture = view.texture();
            load && texture.sample_count() == 1
                && texture
                    .usage()
                    .contains(wgpu::TextureUsages::TEXTURE_BINDING)
                && texture.format().has_depth_aspect()
        });
        indirect.record_cull_pass(
            &self.gpu_device,
            frame.encoder(),
            plan,
            &camera.get_cached_view_projection_matrix(),
            lag,
            depth.as_ref().map(|view| view.texture()),
        );
        indirect.finish_plan(plan);
    }

    /// Access the planned batch starting at `mesh`, if any.
    pub(crate) fn indirect_batch_for(&self, mesh: &Arc<MeshClass>) -> Option<IndirectBatchDraw> {
        self.indirect_plan
            .as_ref()
            .and_then(|plan| plan.by_first_mesh.get(&(Arc::as_ptr(mesh) as usize)).copied())
    }

    /// Discard the frame's indirect plan (end of the mesh flush).
    pub fn clear_indirect_plan(&mut self) {
        self.indirect_plan = None;
    }

    pub(super) fn render_mesh_with_occlusion(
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

        let prepared = self.prepare_model(model)?;
        let prepared = if render_info.camera.surface_detail {
            prepared.rounded_stone.as_ref().unwrap_or(&prepared)
        } else {
            &prepared
        };
        let mesh_render_info = Self::render_info_for_mesh(mesh, render_info);
        let render_info = mesh_render_info.as_ref();

        resources.bind_geometry(render_pass, &prepared);

        // Shared by every sorted material pass of this mesh instance.
        let mut sorted_skin_positions = None;

        for pass in &prepared.material_passes {
            self.draw_material_pass(
                mesh, &prepared, pass, render_info, render_pass, arena, resources,
                &mut sorted_skin_positions, occlusion_mask,
            )?;
        }

        for extra_pass in &render_info.additional_material_passes {
            self.draw_material_pass(
                mesh, &prepared, extra_pass, render_info, render_pass, arena, resources,
                &mut sorted_skin_positions, occlusion_mask,
            )?;
        }

        if occlusion_mask.is_some() {
            resources.clear();
            return Ok(());
        }

        // C++ W3DScene appends W3DShroudMaterialPass after the authored
        // material passes for a non-clear Drawable.
        if mesh.projected_shroud_eligible() && self.projected_shroud.is_some() {
            self.draw_projected_shroud_pass(
                mesh, &prepared, render_info, render_pass, arena, resources,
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
        let Some(projection) = self.projected_shroud.as_ref().map(|p| p.projection()) else {
            return Ok(());
        };
        let shader = ProjectedShroudMaterialPassContract::CXX.shader();
        let vertex_format = if prepared.is_skinned {
            VertexFormat::ProjectedShroudSkinned
        } else {
            VertexFormat::ProjectedShroudBasic
        };
        let pipeline = self.pipeline_mgr.get_or_create(
            &shader, 0, prepared.is_skinned, false, false,
            wgpu::PrimitiveTopology::TriangleList, vertex_format,
            self.color_format, self.depth_format, 0, false,
        );

        let camera_binds =
            self.bind_camera_dynamic(pipeline.as_ref(), render_info, arena, resources)?;
        let model_binds = WgpuMaterialBinds::model(
            self.gpu_device.as_ref(), pipeline.as_ref(), 1, &mesh.transform, render_info,
            0, 0, 0, 0, 0, None,
            [projection.uv_scale[0], projection.uv_scale[1], projection.uv_offset[0], projection.uv_offset[1]],
            [0.0; 4], [0.0; 4],
            [projection.shroud_color[0], projection.shroud_color[1], projection.shroud_color[2], 1.0],
            glam::Vec3::ZERO, arena, Some(1.0), Some(1.0), Some(1.0),
            Some(&self.cascade_placeholder), &mut self.model_groups,
        )?;

        resources.set_pipeline(render_pass, Arc::clone(&pipeline));
        resources.retain_buffer(Arc::clone(&camera_binds.buffer));
        resources.set_bind_group_with_offsets(render_pass, 0, camera_binds.bind_group, &[camera_binds.offset]);
        resources.retain_buffer(Arc::clone(&model_binds.model_buffer));
        resources.retain_buffer(Arc::clone(&model_binds.lighting_buffer));
        resources.set_bind_group_with_offsets(render_pass, 1, model_binds.bind_group, &model_binds.offsets);

        if prepared.is_skinned {
            let identity = [Mat4::IDENTITY];
            let palette = mesh_bone_palette(mesh, &identity);
            let binds = self.bind_skinned_palette(
                pipeline.as_ref(), 2, palette, 0, None, render_info.time, arena,
            )?;
            resources.retain_buffer(binds.bones_buffer);
            resources.retain_buffer(binds.uv_transform_buffer);
            resources.set_bind_group_with_offsets(render_pass, 2, binds.bind_group, &[binds.offset]);
        } else {
            // World-space shroud projection has no authored UV transform.
            const PROJECTED_UV_GROUP: u32 = 2;
            let dummy_instances = self.rigid_dummy_instances();
            let binds = WgpuMaterialBinds::uv_transform_dynamic(
                self.gpu_device.as_ref(), pipeline.as_ref(), PROJECTED_UV_GROUP, None, 0.0,
                arena, &mut self.dynamic_uniform_groups, &mut resources.projected_uv,
                &dummy_instances,
            )?;
            #[cfg(test)]
            if binds.created {
                self.stats.projected_shroud_rigid_uv_binds_created += 1;
            }
            resources.retain_buffer(binds.buffer);
            resources.set_bind_group_with_offsets(render_pass, PROJECTED_UV_GROUP, binds.bind_group, &[binds.offset]);
        }

        let projected_kind = usize::from(prepared.is_skinned);
        let projected_group = match &self.projected_shroud_texture_groups[projected_kind] {
            Some(cached) if Arc::ptr_eq(&cached.pipeline, &pipeline) => Arc::clone(&cached.bind_group),
            _ => {
                let Some(projected) = self.projected_shroud.as_ref() else {
                    return Ok(());
                };
                let bind_group = self.create_projected_shroud_bind_group(pipeline.as_ref(), projected);
                #[cfg(test)]
                {
                    self.stats.projected_shroud_texture_binds_created += 1;
                }
                self.projected_shroud_texture_groups[projected_kind] = Some(ProjectedShroudTextureGroup {
                    pipeline: Arc::clone(&pipeline),
                    bind_group: Arc::clone(&bind_group),
                });
                bind_group
            }
        };
        resources.set_bind_group(render_pass, 3, projected_group);

        resources.bind_geometry(render_pass, &prepared);

        for pass in &prepared.material_passes {
            self.issue_draw_call(prepared, pass, render_pass, 1);
        }
        self.stats.material_passes += prepared.material_passes.len() as u32;
        self.stats.shader_switches += 1;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_material_pass(
        &mut self,
        mesh: &MeshClass,
        prepared: &PreparedMeshModel,
        pass: &MaterialPassClass,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
        sorted_skin_positions: &mut Option<Arc<[Vec4]>>,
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
        let force_two_sided = should_force_two_sided(mesh, render_info);

        // C++ Drawable::setStealthLook drives instance opacity while preserving
        // the authored material without punching solid silhouettes into soft depth.
        let mut pipeline_shader = pass.shader;
        if mesh.presentation_opacity() < 0.999 {
            if matches!(pass.shader.blend_mode(), MaterialBlendMode::Opaque) {
                pipeline_shader.set_alpha_blend_enable(true);
            }
            if occlusion_mask.is_none() {
                pipeline_shader.set_depth_mask(DepthMaskType::Disable);
            }
        }

        // Only opaque indirect runs with a single diffuse stage have no
        // per-mesh construction, weathering or disintegration effects.
        let layout = if !prepared.single_bone || !stage_masks.uses_only_first_uv() {
            SkinLayout::Full
        } else if resources.indirect_batch.is_some()
            && prepared.material_passes.len() == 1
            && stage_masks.mask == 1 && stage_masks.hints == 0 && stage_masks.cube_mask & 1 == 0
            && mesh.construction_front.is_none() && prepared.stone_mask == 0
            && let Some(buffer) = &prepared.field_vertices
        {
            resources.bind_field_vertices(render_pass, buffer);
            SkinLayout::Field
        } else {
            SkinLayout::Compact
        };
        let pipeline = self.pipeline_mgr.get_or_create_with_occlusion(
            &pipeline_shader, layout, prepared.is_skinned,
            render_info.lighting.is_some(), render_info.fog.is_some(),
            wgpu::PrimitiveTopology::TriangleList, vertex_format,
            self.color_format, self.depth_format, 0, force_two_sided, occlusion_mask,
        );
        let camera_binds =
            self.bind_camera_dynamic(pipeline.as_ref(), render_info, arena, resources)?;

        let vertex_material = pass.get_vertex_material();
        let (material_diffuse, material_specular, material_emissive) =
            material_properties(vertex_material);
        let additive_ambient = drawable_additive_ambient(render_info, vertex_material);
        let opacity = if resources.skin_count > 0 { 1.0 } else { mesh.presentation_opacity() };
        let material_overrides = [
            render_info.alpha_override * opacity,
            render_info.material_pass_alpha_override,
            render_info.material_pass_emissive_override,
            0.0,
        ];
        let (visibility_alpha, visibility_falloff, is_explored) =
            mesh.frozen_fow_visibility().model_uniform_values();

        let model_binds = WgpuMaterialBinds::model(
            self.gpu_device.as_ref(), pipeline.as_ref(), MESH_MODEL_GROUP, &mesh.transform,
            render_info, stage_masks.mask,
            // Bits 13-15 select the refined stone finish, snow, and grey variants.
            stage_masks.cube_mask | prepared.stone_mask,
            stage_masks.hints, stage_masks.alpha_mask, stage_masks.uv_channels,
            mesh.construction_front, material_diffuse, material_specular, material_emissive,
            material_overrides, additive_ambient, arena,
            Some(visibility_alpha), Some(visibility_falloff), Some(is_explored),
            Some(&self.cascade_placeholder), &mut self.model_groups,
        )?;
        resources.retain_buffer(Arc::clone(&camera_binds.buffer));
        resources.retain_buffer(Arc::clone(&model_binds.model_buffer));
        resources.retain_buffer(Arc::clone(&model_binds.lighting_buffer));

        let (material_group, uv_group, uv_offset) = self.bind_pass_uv_and_textures(
            mesh, prepared.is_skinned, &pipeline, pass, render_info.time, arena, resources,
        )?;
        self.submit_or_sort_material_pass(
            mesh, prepared, pass, render_info, render_pass, resources, pipeline,
            camera_binds.bind_group, camera_binds.offset, material_group, uv_group, uv_offset,
            model_binds.bind_group, &model_binds.offsets, sorted_skin_positions, occlusion_mask,
        );

        self.stats.material_passes += 1;
        self.stats.shader_switches += 1;
        if stage_masks.mask != 0 {
            self.stats.texture_switches += 1;
        }
        Ok(())
    }
}
