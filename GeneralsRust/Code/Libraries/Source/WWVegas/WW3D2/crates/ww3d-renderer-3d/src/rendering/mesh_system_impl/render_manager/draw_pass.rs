//! Render-pass command state tracking, shadow-volume orchestration, sorted
//! translucency submission, decal/FVF container drawing, and static-sort pass
//! flushing for [`MeshRenderManager`].

use super::super::shadow_cache::{ShadowCacheStats, ShadowVolumeCache};
use super::gpu_upload::PreparedMeshModel;
use super::material_binds::{apply_pass_bind_groups, mesh_bone_palette};
use super::MeshRenderManager;
use crate::bounding_volumes::aabox::AABoxClass;
use crate::material_system::MaterialPassClass;
use crate::render_object_system::RenderInfoClass;
use crate::rendering::frame_uniform_arena::{FrameUniformArena, FrameUniformSlice};
use crate::rendering::lighting_system::LightType;
use crate::rendering::mesh_system::{
    DX8FVFCategoryContainer, DX8PolygonRendererClass, DX8TextureCategoryClass, MeshClass,
    StaticSortEntry, StaticSortManager,
};
use crate::rendering::wgpu_renderer::indirect_draw::{CullUniforms, IndirectDrawSystem};
use crate::rendering::wgpu_renderer::wgpu_material_binds::PassUvBinding;
use crate::rendering::wgpu_renderer::wgpu_pipeline_manager::{
    MAX_TEXTURE_STAGES, OcclusionMaskLayer,
};
use crate::texture_system::TextureClass;
use glam::{Mat4, Vec3, Vec4};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use ww3d_core::errors::W3DResult as W3dResult;

fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Direction the first enabled directional light travels (C++ volumetric
/// shadows use `TheGlobalData->m_terrainLightPos[0]`, the sun).
fn sun_direction(render_info: &RenderInfoClass) -> Vec3 {
    render_info
        .lighting
        .as_ref()
        .and_then(|environment| {
            environment.lights.iter().find(|light| {
                light.enabled
                    && light.light_type == LightType::Directional
                    && light.direction.length_squared() > 1e-6
            })
        })
        .map(|light| light.direction)
        .unwrap_or(Vec3::new(0.35, -0.85, 0.35))
}

pub(super) struct LastCameraBind {
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) bind_group: Arc<wgpu::BindGroup>,
    pub(super) buffer: Arc<wgpu::Buffer>,
    pub(super) offset: u32,
}

pub(super) struct LastColorBuffer {
    pub(super) bytes: Vec<u8>,
    pub(super) buffer: Arc<wgpu::Buffer>,
}

pub(super) struct LastMaterialBind {
    pub(super) pipeline: Arc<wgpu::RenderPipeline>,
    pub(super) stages: [Option<Arc<TextureClass>>; MAX_TEXTURE_STAGES],
    pub(super) colors: [Arc<wgpu::Buffer>; 2],
    pub(super) bind_group: Arc<wgpu::BindGroup>,
}

pub(super) struct LastSkinnedBind {
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) slot: u32,
    pub(super) uv_key: (u32, [i32; 4], [u32; 4], u32),
    pub(super) palette_bytes: Vec<u8>,
    pub(super) bind_group: Arc<wgpu::BindGroup>,
    pub(super) bones_buffer: Arc<wgpu::Buffer>,
    pub(super) uv_transform_buffer: Arc<wgpu::Buffer>,
    pub(super) offset: u32,
}

#[derive(Default)]
pub struct RenderPassResources {
    pub(super) skin_records: Vec<Mat4>,
    pub(super) skin_pose_offsets: Vec<usize>,
    pub(super) skin_stride: u32,
    pub(super) skin_count: u32,
    pub(super) rigid_uv: Option<PassUvBinding>,
    pub(super) projected_uv: Option<PassUvBinding>,
    pub(super) last_camera: Option<LastCameraBind>,
    pub(super) last_diffuse_colors: Option<LastColorBuffer>,
    pub(super) last_illumination_colors: Option<LastColorBuffer>,
    pub(super) last_material: Option<LastMaterialBind>,
    pub(super) last_skinned: Option<LastSkinnedBind>,
    buffers: Vec<Arc<wgpu::Buffer>>,
    command_state: ConsecutiveCommandState<wgpu::RenderPipeline, wgpu::BindGroup>,
    // Slot zero and the index buffer are always bound as full slices.
    vertex_zero: Option<Arc<wgpu::Buffer>>,
    index: Option<(Arc<wgpu::Buffer>, wgpu::IndexFormat)>,
    /// Single CameraUniform slice staged once per render pass and shared across
    /// every mesh draw in that pass.
    pub(super) camera_slice: Option<FrameUniformSlice>,
    /// Active rigid indirect batch for the mesh being drawn: the draw consumes
    /// the compute-culled dense instance span and the batch's indirect args.
    pub(super) indirect_batch: Option<crate::rendering::mesh_system::IndirectBatchDraw>,
}

/// Tracks the last pipeline and dynamic-offset bind groups bound on the four
/// mesh slots so consecutive identical binds can be skipped without aliasing
/// addresses across mesh clears.
pub(super) struct ConsecutiveCommandState<P, G> {
    pipeline: Option<Arc<P>>,
    groups: [Option<(Arc<G>, [Option<u32>; 2])>; 4],
}

impl<P, G> Default for ConsecutiveCommandState<P, G> {
    fn default() -> Self {
        Self {
            pipeline: None,
            groups: Default::default(),
        }
    }
}

impl<P, G> ConsecutiveCommandState<P, G> {
    pub(super) fn pipeline_needs_set(&mut self, pipeline: &Arc<P>) -> bool {
        if self
            .pipeline
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, pipeline))
        {
            return false;
        }
        self.pipeline = Some(Arc::clone(pipeline));
        self.groups = Default::default();
        true
    }

    pub(super) fn group_needs_set(&mut self, slot: u32, group: &Arc<G>, offsets: &[u32]) -> bool {
        let Some(bound) = self.groups.get_mut(slot as usize) else {
            return true;
        };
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
    pub(super) fn clear(&mut self) {
        self.buffers.clear();
    }

    pub(super) fn clear_skin_batch(&mut self) {
        self.skin_records.clear();
        self.skin_stride = 0;
        self.skin_count = 0;
    }

    fn invalidate_command_state(&mut self) {
        self.command_state = ConsecutiveCommandState::default();
        self.vertex_zero = None;
        self.index = None;
    }

    pub(super) fn set_vertex_buffer(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        slot: u32,
        buffer: Arc<wgpu::Buffer>,
    ) {
        if slot == 0
            && self
                .vertex_zero
                .as_ref()
                .is_some_and(|old| Arc::ptr_eq(old, &buffer))
        {
            return;
        }
        render_pass.set_vertex_buffer(slot, buffer.slice(..));
        if slot == 0 {
            self.vertex_zero = Some(buffer);
        } else {
            self.buffers.push(buffer);
        }
    }

    pub(super) fn set_index_buffer(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        buffer: Arc<wgpu::Buffer>,
        format: wgpu::IndexFormat,
    ) {
        if self
            .index
            .as_ref()
            .is_some_and(|(old, kind)| *kind == format && Arc::ptr_eq(old, &buffer))
        {
            return;
        }
        render_pass.set_index_buffer(buffer.slice(..), format);
        self.index = Some((buffer, format));
    }

    pub(super) fn retain_buffer(&mut self, buffer: Arc<wgpu::Buffer>) {
        if !self.buffers.iter().any(|old| Arc::ptr_eq(old, &buffer)) {
            self.buffers.push(buffer);
        }
    }

    pub(super) fn set_bind_group_with_offsets(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        slot: u32,
        bind_group: Arc<wgpu::BindGroup>,
        offsets: &[u32],
    ) {
        if self
            .command_state
            .group_needs_set(slot, &bind_group, offsets)
        {
            render_pass.set_bind_group(slot, bind_group.as_ref(), offsets);
        }
    }

    pub(super) fn set_bind_group(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        slot: u32,
        bind_group: Arc<wgpu::BindGroup>,
    ) {
        self.set_bind_group_with_offsets(render_pass, slot, bind_group, &[]);
    }

    pub(super) fn set_pipeline(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        pipeline: Arc<wgpu::RenderPipeline>,
    ) {
        if self.command_state.pipeline_needs_set(&pipeline) {
            render_pass.set_pipeline(pipeline.as_ref());
        }
    }
}

impl MeshRenderManager {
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
            self.render_skin_runs(
                opaque_meshes,
                false,
                render_info,
                render_pass,
                arena,
                &mut pass_resources,
            )?;
            if !shadow_casters.is_empty() && self.stencil_available() {
                self.record_shadow_volumes(render_pass, shadow_casters, render_info);
                // This pass writes pipeline and group state directly, outside
                // RenderPassResources' tracked setters.
                pass_resources.invalidate_command_state();
            }
            self.render_skin_runs(
                blended_meshes,
                true,
                render_info,
                render_pass,
                arena,
                &mut pass_resources,
            )?;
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
            self.render_skin_runs(
                opaque_meshes,
                false,
                render_info,
                render_pass,
                arena,
                &mut pass_resources,
            )?;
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
                super::super::soft_shadow::SoftShadowResolve::new(
                    device,
                    color_format,
                    depth_format,
                )
            })
            .record_mask(
                device,
                self.gpu_device.queue(),
                encoder,
                depth,
                shadow_color,
                timing,
            );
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
            self.render_skin_runs(
                blended_meshes,
                true,
                render_info,
                render_pass,
                arena,
                &mut pass_resources,
            )?;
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

    /// Borrow the lazily initialized GPU indirect-draw system, if created.
    #[inline]
    pub fn indirect_draw(&self) -> Option<&IndirectDrawSystem> {
        self.indirect_draw.as_ref()
    }

    /// Mutably borrow the lazily initialized GPU indirect-draw system, if created.
    #[inline]
    pub fn indirect_draw_mut(&mut self) -> Option<&mut IndirectDrawSystem> {
        self.indirect_draw.as_mut()
    }

    /// Lazily create (or return the existing) per-manager
    /// [`IndirectDrawSystem`], initially sized for `max_prototypes` buckets and
    /// `max_instances` objects.
    ///
    /// Preserves an existing system without reallocating when called again;
    /// multi-draw indirect is enabled when the device supports
    /// [`wgpu::Features::MULTI_DRAW_INDIRECT_COUNT`].
    pub fn ensure_indirect_draw(
        &mut self,
        max_prototypes: u32,
        max_instances: u32,
    ) -> &mut IndirectDrawSystem {
        let gpu = Arc::clone(&self.gpu_device);
        self.indirect_draw.get_or_insert_with(|| {
            let device = gpu.wgpu_device();
            let supports_multi_draw_indirect = device
                .features()
                .contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT);
            IndirectDrawSystem::with_capacity(
                device,
                max_prototypes as usize,
                max_instances as usize,
                supports_multi_draw_indirect,
            )
        })
    }

    /// Upload `uniforms` and encode the indirect-draw reset and cull/compact
    /// compute passes into `encoder`.
    ///
    /// Returns `false` when [`Self::indirect_draw`] is `None`, has no uploaded
    /// prototypes, or `uniforms.prototype_count == 0`.
    pub fn dispatch_indirect_cull(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        uniforms: &CullUniforms,
    ) -> bool {
        let Some(system) = self.indirect_draw.as_ref() else {
            return false;
        };
        if system.prototype_count() == 0 || uniforms.prototype_count == 0 {
            return false;
        }
        system.update_uniforms(self.gpu_device.queue(), uniforms);
        system.dispatch_cull(encoder, uniforms.prototype_count, uniforms.object_count);
        true
    }

    /// Record indirect indexed draws for `prototype_range` into `pass`.
    ///
    /// Returns `false` when [`Self::indirect_draw`] is `None`, has no uploaded
    /// prototypes, or `prototype_range` is empty after clamping to uploaded
    /// prototypes.
    pub fn record_indirect_draws<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        prototype_range: std::ops::Range<u32>,
    ) -> bool {
        let Some(system) = self.indirect_draw.as_ref() else {
            return false;
        };
        let start = prototype_range.start.min(system.prototype_count());
        let end = prototype_range.end.min(system.prototype_count());
        if start >= end {
            return false;
        }
        system.record_draws(pass, start..end);
        true
    }

    /// Borrow the lazily initialized per-manager shadow-volume cache, if created.
    #[inline]
    pub(in crate::rendering::mesh_system) fn shadow_cache(&self) -> Option<&ShadowVolumeCache> {
        self.shadow_cache.as_ref()
    }

    /// Borrow or lazily initialize the per-manager shadow-volume cache.
    #[inline]
    pub(in crate::rendering::mesh_system) fn shadow_cache_mut(&mut self) -> &mut ShadowVolumeCache {
        self.shadow_cache.get_or_insert_with(ShadowVolumeCache::new)
    }

    /// Per-frame hit/rebuild counters and resident bytes for the shadow cache,
    /// or `None` while the cache has not been initialized.
    #[inline]
    pub fn shadow_cache_stats(&self) -> Option<ShadowCacheStats> {
        self.shadow_cache.as_ref().map(ShadowVolumeCache::stats)
    }

    /// Reclaim retired, idle, and over-capacity shadow-cache entries and
    /// compact its static arena. Returns `0` while uninitialized.
    pub fn prune_shadow_cache(&mut self) -> usize {
        self.shadow_cache
            .as_mut()
            .map_or(0, ShadowVolumeCache::prune_dead)
    }

    /// Mark cached shadow casters whose extruded world bounds intersect `aabb`
    /// dirty. Returns `0` while uninitialized.
    pub fn invalidate_shadow_region(&mut self, aabb: AABoxClass) -> usize {
        self.shadow_cache
            .as_mut()
            .map_or(0, |cache| cache.invalidate_region(aabb))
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
            let mut renderer = super::super::shadow_volume::ShadowVolumeRenderer::new(
                device,
                color_format,
                depth_format,
            );
            if let Some(argb) = shadow_color {
                renderer.set_shadow_color_argb(argb);
            }
            renderer
        });
        let (queue, view_proj) = (
            self.gpu_device.queue(),
            render_info.camera.get_cached_view_projection_matrix(),
        );
        let light = sun_direction(render_info);
        let drawn = if stencil_only {
            volumes.record_stencil(device, queue, render_pass, casters, view_proj, light)
        } else {
            Some(volumes.record(device, queue, render_pass, casters, view_proj, light))
        };
        self.last_shadow_volume_quads = drawn.unwrap_or(0);
        drawn
    }

    /// Select the lighting environment owned by this `MeshClass` when one has
    /// been frozen by its source `Drawable`. The ordinary scene environment
    /// remains the fallback. C++ allows a render object to carry a distinct
    /// environment (the W3D ghost branch uses its always-fogged environment).
    pub(super) fn render_info_for_mesh<'a>(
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
        let mut run: Vec<Arc<MeshClass>> = Vec::new();
        let flush_run = |mgr: &mut Self,
                         run: &mut Vec<Arc<MeshClass>>,
                         render_pass: &mut wgpu::RenderPass<'_>,
                         arena: &mut FrameUniformArena,
                         resources: &mut RenderPassResources|
         -> W3dResult<()> {
            if run.is_empty() {
                return Ok(());
            }
            let result = if run.len() > 1 {
                mgr.render_skin_runs_with_occlusion(
                    run,
                    None,
                    render_info,
                    render_pass,
                    arena,
                    resources,
                    Some(layer),
                )
            } else {
                mgr.render_mesh_with_occlusion(
                    &run[0],
                    render_info,
                    render_pass,
                    arena,
                    resources,
                    Some(layer),
                )
            };
            run.clear();
            result
        };
        for mesh in meshes {
            let model = mesh.model.as_ref().filter(|model| model.is_skinned());
            let same_run = match (run.first().and_then(|first| first.model.as_ref()), model) {
                (Some(run_model), Some(next_model)) => Arc::ptr_eq(run_model, next_model),
                _ => false,
            };
            if same_run {
                run.push(Arc::clone(mesh));
                continue;
            }
            flush_run(self, &mut run, render_pass, arena, &mut resources)?;
            if model.is_some() {
                run.push(Arc::clone(mesh));
            } else {
                self.render_mesh_with_occlusion(
                    mesh,
                    render_info,
                    render_pass,
                    arena,
                    &mut resources,
                    Some(layer),
                )?;
            }
        }
        flush_run(self, &mut run, render_pass, arena, &mut resources)
    }

    pub(super) fn render_mesh(
        &mut self,
        mesh: &Arc<MeshClass>,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<()> {
        self.render_mesh_with_occlusion(mesh, render_info, render_pass, arena, resources, None)
    }

    /// Either enqueue a material pass into this renderer's per-triangle sorting
    /// pool or record its draw immediately.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn submit_or_sort_material_pass(
        &mut self,
        mesh: &MeshClass,
        prepared: &PreparedMeshModel,
        pass: &MaterialPassClass,
        render_info: &RenderInfoClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        resources: &mut RenderPassResources,
        pipeline: Arc<wgpu::RenderPipeline>,
        camera_group: Arc<wgpu::BindGroup>,
        camera_offset: u32,
        material_group: Arc<wgpu::BindGroup>,
        uv_group: Arc<wgpu::BindGroup>,
        uv_offset: u32,
        model_group: Arc<wgpu::BindGroup>,
        model_offsets: &[u32],
        sorted_skin_positions: &mut Option<Arc<[Vec4]>>,
        occlusion_mask: Option<OcclusionMaskLayer>,
    ) {
        let sorting = mesh.model.as_ref().is_some_and(|model| {
            self.renderer_3d
                .as_ref()
                .map(|r3d| {
                    DX8FVFCategoryContainer::sorting_for_mesh(
                        r3d,
                        model.flags,
                        mesh.get_sort_level(),
                    )
                })
                .unwrap_or(false)
        });
        if sorting && occlusion_mask.is_none() {
            // C++ Insert_Triangles keeps the world and view transforms the
            // node was drawn with; Flush_Sorting_Pool sorts by their product.
            let world_view = render_info.camera.get_cached_view_matrix() * mesh.transform;
            let groups = vec![camera_group, material_group, uv_group, model_group];
            let offsets = vec![
                vec![camera_offset],
                Vec::new(),
                vec![uv_offset],
                model_offsets.to_vec(),
            ];
            let posed_positions = if prepared.is_skinned {
                let identity = [Mat4::IDENTITY];
                let palette = mesh_bone_palette(mesh, &identity);
                Some(Arc::clone(sorted_skin_positions.get_or_insert_with(|| {
                    ww3d_gpu::skin_sorting_positions(
                        &prepared.positions,
                        &prepared.influences,
                        palette,
                    )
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
            apply_pass_bind_groups(
                resources,
                render_pass,
                pipeline,
                camera_group,
                camera_offset,
                material_group,
                uv_group,
                uv_offset,
                model_group,
                model_offsets,
            );
            if let Some(batch) = resources.indirect_batch.filter(|batch| !batch.skinned) {
                // Rigid GPU-culled indirect batch: pass 0 owns the whole index
                // range the args were built from (batches are single-pass).
                if pass.get_pass_index() == 0 && prepared.index_buffer.is_some()
                    && let Some(indirect_buf) = self
                        .gpu_indirect
                        .as_ref()
                        .and_then(|indirect| indirect.indirect_buffer())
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
    }

    /// C++ `SortingRendererClass::Insert_Triangles` for one material pass.
    pub(super) fn enqueue_sorted_material_pass(
        &mut self,
        prepared: &PreparedMeshModel,
        pass: &MaterialPassClass,
        pipeline: &Arc<wgpu::RenderPipeline>,
        bind_groups: Vec<Arc<wgpu::BindGroup>>,
        bind_group_offsets: Vec<Vec<u32>>,
        world_view: Mat4,
        skinned_positions: Option<Arc<[Vec4]>>,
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

    pub(super) fn issue_draw_call(
        &mut self,
        prepared: &PreparedMeshModel,
        pass: &MaterialPassClass,
        render_pass: &mut wgpu::RenderPass<'_>,
        instances: u32,
    ) {
        let pass_index = pass.get_pass_index();
        // C++ DX8 mesh rendering semantics (`MeshClass::Render_Material_Pass` /
        // `DX8PolygonRendererList`): a material pass only re-draws polygon
        // renderers authored for that pass index. A pass with no authored range
        // owns no geometry and must not fall back to drawing the whole mesh.
        let (start_index, count) = if pass_index < prepared.pass_index_ranges.len() {
            prepared.pass_index_ranges[pass_index]
        } else {
            (0, 0)
        };
        if prepared.index_buffer.is_some() && count > 0 {
            render_pass.draw_indexed(start_index..start_index + count, 0, 0..instances);
            self.stats.draw_calls += 1;
            self.stats.triangles_rendered += count / 3 * instances;
        } else if count > 0 {
            render_pass.draw(0..prepared.vertex_count, 0..instances);
            self.stats.draw_calls += 1;
            self.stats.triangles_rendered += prepared.vertex_count / 3 * instances;
        }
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
            let mut guard = lock_or_recover(&category.render_tasks);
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
        if let Some((entries, sort_levels)) = self
            .renderer_3d
            .as_ref()
            .and_then(|r| StaticSortManager::snapshot_static_sort_list(r))
        {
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
        if let Some(r3d) = self.renderer_3d.as_ref() {
            StaticSortManager::flush_static_sort_list(r3d);
        }
        Ok(())
    }

    pub fn add_decal_to_queue(&mut self, decal: Arc<MeshClass>) {
        self.decal_queue.push(decal);
    }

    pub fn register_fvf_container(&mut self, container: Arc<DX8FVFCategoryContainer>) {
        self.fvf_containers.push(container);
    }

    /// One rigid/skin container per sorting bit. C++ reuses a container with
    /// the same `Is_Sorting`.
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
            let dist_a = a.get_bounding_sphere().center.distance_squared(camera_pos);
            let dist_b = b.get_bounding_sphere().center.distance_squared(camera_pos);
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
