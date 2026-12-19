#![allow(clippy::all)]
#![allow(clippy::pedantic)]
#![allow(clippy::nursery)]
#![allow(clippy::cargo)]
#![allow(dead_code)]
#![allow(unused_imports)]
#![allow(unused_variables)]
#![allow(unused_mut)]
#![allow(unused_assignments)]
#![allow(deprecated)]
#![allow(nonstandard_style)]
#![allow(mismatched_lifetime_syntaxes)]
#![allow(unexpected_cfgs)]
#![allow(private_interfaces)]

//! WW3D Renderer - Complete WGPU-based 3D Graphics Engine
//!
//! This crate provides the complete rendering system for WW3D, implementing
//! all the features that were in the original C++ DirectX8 renderer.
#![allow(hidden_glob_reexports)]
#![allow(ambiguous_glob_reexports)]

pub mod animation_evaluator;
pub mod animation_synchronization;
pub mod asset_integration;
pub mod core;
pub mod effects_integration;
pub mod environment_mapping;
pub mod math;
pub mod mesh;
pub mod particle_bridge;
pub mod pointgr;
mod render_batch;
pub mod rendering;
pub mod seglinerenderer;
pub mod utils;
pub mod w3d_animation_loader;
pub mod w3d_renderer;

// Alias for backward compatibility
pub mod math_utilities {
    // Standardize on glam for 2025
    pub use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
    // Legacy-friendly aliases
    pub type Vector3 = Vec3;
    pub type Vector4 = Vec4;
    pub type Matrix4 = Mat4;
}
// DX8 re-exports removed; WGPU is the renderer path
pub mod config;
pub mod process_state;
pub use process_state::Renderer3dRuntime;

#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;
pub mod lod_system;
pub mod material_system;
pub mod render_object_system;
pub mod scene_system;
pub mod texture_system;

use crate::animation_synchronization::AnimationFrameInput;
use crate::render_object_system::RenderInfoClass as RendererRenderInfoClass;
use crate::rendering::frame_graph::{
    FrameGraph, FrameGraphPass, FrameGraphPassContext, FrameGraphQueue,
};
use crate::rendering::frame_uniform_arena::FrameUniformArena;
use crate::rendering::lighting_system::LightEnvironmentClass;
use crate::rendering::shadow_system::shadow_map::ShadowCasterSubmission;
use crate::rendering::swapchain_state::{
    RendererSwapchainState, SwapchainFormatSet, make_surface_config,
};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub use crate::core::error::{Error, RendererResult};
pub use ww3d_assets::AssetManager;
pub use ww3d_core::ww3d::Ww3dContext;
use ww3d_core::errors::{W3DError, W3DResult};

const FRAME_UNIFORM_ARENA_SIZE: usize = 512 * 1024;
const FRAME_IN_FLIGHT: usize = 3;

// Re-export commonly used types
pub use rendering::camera_system::Camera;
pub use rendering::camera_system::camera::{
    CameraClass, CameraUtils, ProjectionResType, ProjectionType,
};
pub use rendering::camera_system::frustum::{
    Frustum as CameraFrustum, FrustumClass as CameraFrustumClass, Plane3 as CameraPlane,
};
pub use rendering::camera_system::viewport::ViewportClass;
pub use rendering::mesh_system::*;
use ww3d_core::*;
pub use ww3d_core::w3d_format;
pub use ww3d_geometry::*;
// THE_DX8_MESH_RENDERER removed with DX8 path
pub use lod_system::*;
pub use render_object_system::*;
pub use scene_system::*;

// Re-export geometry types for convenience
pub use ww3d_collision::bounding_volumes::aabox::AABoxClass;
pub use ww3d_collision::bounding_volumes::obbox::OBBoxClass;
pub use ww3d_collision::bounding_volumes::sphere::SphereClass;

// Re-export high-level renderer API
pub use rendering::batching::batch_renderer::{
    BatchRenderer, BatchStats, BatchVertex, InstanceData, MaterialKey,
};
pub use w3d_renderer::W3DRenderer;

/// Attachment record emitted during rendering for gameplay hooks.
#[derive(Debug, Clone, Default)]
pub struct AttachmentRecord {
    pub name: String,
    pub parent_label: String,
}

// Alias for backward compatibility
pub mod bounding_volumes {
    pub use ww3d_collision::bounding_volumes::{
        aabox::AABoxClass as AABox, obbox::OBBoxClass as OBBox, sphere::SphereClass as Sphere,
    };

    // Submodule for AABox
    pub mod aabox {
        pub use ww3d_collision::bounding_volumes::aabox::AABoxClass;
    }

    // Submodule for Sphere
    pub mod sphere {
        pub use ww3d_collision::bounding_volumes::sphere::SphereClass;
    }

    // Stub for PlaneClass
    #[derive(Debug, Clone)]
    pub struct PlaneClass {
        pub normal: glam::Vec3,
        pub distance: f32,
    }

    impl PlaneClass {
        pub fn new(normal: glam::Vec3, distance: f32) -> Self {
            Self { normal, distance }
        }
    }
}

// Particle system integration through traits

// Placeholder vertex for simple demos
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
}

// Guard for managing render pass lifetime
pub struct RenderPassGuard<'a> {
    render_pass: ww3d_gpu::command::RenderPass<'a>,
}

impl<'a> RenderPassGuard<'a> {
    /// Borrow the underlying command pass wrapper
    pub fn command_pass(&mut self) -> &mut ww3d_gpu::command::RenderPass<'a> {
        &mut self.render_pass
    }

    /// Consume the guard and return the underlying command pass.
    pub fn into_command_pass(self) -> ww3d_gpu::command::RenderPass<'a> {
        self.render_pass
    }

    /// Borrow the underlying wgpu render pass for advanced operations
    pub fn wgpu_pass(&mut self) -> &mut wgpu::RenderPass<'a> {
        self.render_pass.inner()
    }

    /// Set the current render pipeline
    pub fn set_pipeline(&mut self, pipeline: &'a ww3d_gpu::pipeline::RenderPipeline) {
        self.render_pass.set_pipeline(pipeline);
    }

    /// Set vertex buffer
    pub fn set_vertex_buffer(&mut self, slot: u32, buffer: &'a ww3d_gpu::Buffer, offset: u64) {
        self.render_pass.set_vertex_buffer(slot, buffer, offset);
    }

    /// Set index buffer
    pub fn set_index_buffer(
        &mut self,
        buffer: &'a ww3d_gpu::Buffer,
        offset: u64,
        format: wgpu::IndexFormat,
    ) {
        self.render_pass.set_index_buffer(buffer, offset, format);
    }

    /// Set bind group
    pub fn set_bind_group(&mut self, index: u32, bind_group: &'a wgpu::BindGroup) {
        self.render_pass.set_bind_group(index, bind_group, &[]);
    }

    /// Draw primitives
    pub fn draw(&mut self, vertices: std::ops::Range<u32>, instances: std::ops::Range<u32>) {
        self.render_pass.draw(vertices, instances);
    }

    /// Draw indexed primitives
    pub fn draw_indexed(
        &mut self,
        indices: std::ops::Range<u32>,
        base_vertex: i32,
        instances: std::ops::Range<u32>,
    ) {
        self.render_pass
            .draw_indexed(indices, base_vertex, instances);
    }
}

// Modern renderer integrated with GPU layer
pub struct Renderer {
    gpu_device: std::sync::Arc<ww3d_gpu::device::GpuDevice>,
    pipeline_manager: ww3d_gpu::pipeline::PipelineManager,
    texture_manager: ww3d_gpu::texture::TextureManager,
    buffer_manager: ww3d_gpu::buffer::BufferManager,
    frame_uniform_arenas: Vec<FrameUniformArena>,
    frame_uniform_index: usize,
    /// Prepared frame-graph queues + non-mesh static entries stashed by
    /// `prepare_indirect_frame` so the mesh flush reuses the exact ordering
    /// the indirect plan was built from.
    early_flush: Option<(
        rendering::frame_graph::FrameGraphPreparedQueues,
        Vec<std::sync::Arc<dyn crate::render_object_system::RenderObjClass>>,
    )>,
    swapchain_state: Option<RendererSwapchainState>,

    mesh_render_manager: rendering::mesh_system::MeshRenderManager,
    // Registration observes model identity; submitted meshes own its lifetime.
    registered_mesh_models: HashMap<usize, std::sync::Weak<rendering::mesh_system::MeshModelClass>>,
    frame_graph: FrameGraph,
    camera: Option<rendering::camera_system::CameraClass>,
    enable_lighting: bool,
    light_environment: Option<LightEnvironmentClass>,
    pending_attachments: Vec<AttachmentRecord>,
    pending_shadow_caster_submissions: Vec<ShadowCasterSubmission>,

    /// Animation frame coordinator - synchronizes all animation systems
    animation_coordinator: animation_synchronization::AnimationFrameCoordinator,
    /// Session WW3D context (owned by display/WgpuMainRenderer).
    ww3d: Option<std::sync::Arc<Ww3dContext>>,
    /// Session renderer-3d runtime (config/sort/texture/id state).
    renderer_3d: Option<std::sync::Arc<crate::process_state::Renderer3dRuntime>>,
}


impl Renderer {
    pub fn set_ww3d(&mut self, ww3d: std::sync::Arc<Ww3dContext>) {
        self.ww3d = Some(ww3d);
    }

    pub fn lookup_gpu_anim_clip(
        &self,
        key: u64,
    ) -> Option<rendering::mesh_system::GpuAnimClipHandle> {
        self.mesh_render_manager.lookup_gpu_anim_clip(key)
    }

    pub fn register_gpu_anim_clip(
        &mut self,
        key: u64,
        bone_count: u16,
        num_frames: u32,
        matrices: &[glam::Mat4],
    ) -> rendering::mesh_system::GpuAnimClipHandle {
        self.mesh_render_manager
            .register_gpu_anim_clip(key, bone_count, num_frames, matrices)
    }

    pub fn gpu_anim_clip_count(&self) -> usize {
        self.mesh_render_manager.gpu_anim_clip_count()
    }

    pub fn set_renderer_3d(
        &mut self,
        r3d: std::sync::Arc<crate::process_state::Renderer3dRuntime>,
    ) {
        self.frame_graph.renderer_3d = Some(std::sync::Arc::clone(&r3d));
        self.mesh_render_manager.renderer_3d = Some(std::sync::Arc::clone(&r3d));
        self.renderer_3d = Some(r3d);
    }

    pub fn renderer_3d(&self) -> Option<&crate::process_state::Renderer3dRuntime> {
        self.renderer_3d.as_deref()
    }

    pub fn ww3d(&self) -> Option<&Ww3dContext> {
        self.ww3d.as_deref()
    }

    /// Create a new renderer with GPU integration
    pub fn new(gpu_device: std::sync::Arc<ww3d_gpu::device::GpuDevice>) -> Self {
        let pipeline_manager = ww3d_gpu::pipeline::PipelineManager::new(gpu_device.clone());
        let texture_manager = ww3d_gpu::texture::TextureManager::new(gpu_device.clone());
        let buffer_manager = ww3d_gpu::buffer::BufferManager::new(gpu_device.clone());
        let mesh_render_manager =
            rendering::mesh_system::MeshRenderManager::new(gpu_device.clone());
        let mut frame_uniform_arenas = Vec::with_capacity(FRAME_IN_FLIGHT);
        for _ in 0..FRAME_IN_FLIGHT {
            frame_uniform_arenas.push(FrameUniformArena::new(
                &gpu_device,
                FRAME_UNIFORM_ARENA_SIZE,
            ));
        }

        Self {
            gpu_device,
            pipeline_manager,
            texture_manager,
            buffer_manager,
            frame_uniform_arenas,
            frame_uniform_index: 0,
            early_flush: None,
            swapchain_state: None,
            mesh_render_manager,
            registered_mesh_models: HashMap::new(),
            frame_graph: FrameGraph::new(),
            camera: None,
            enable_lighting: true,
            light_environment: None,
            pending_attachments: Vec::new(),
            pending_shadow_caster_submissions: Vec::new(),
            animation_coordinator: animation_synchronization::AnimationFrameCoordinator::new(),
            ww3d: None,
            renderer_3d: None,
        }
    }

    /// Execute a closure with mutable access to the active renderer.
    pub fn with_active_mut<F, R>(ww3d: &Ww3dContext, f: F) -> RendererResult<R>
    where
        F: FnOnce(&mut Renderer) -> RendererResult<R>,
    {
        let renderer = ww3d.get_current_renderer()
            .ok_or_else(|| Error::NotInitialized("renderer not active".to_string()))?;
        let binding = renderer.handle();
        let mut backend_guard = binding.lock().unwrap_or_else(|p| p.into_inner());

        let handle = backend_guard
            .as_any_mut()
            .downcast_mut::<rendering::wgpu_main_renderer::WgpuCoreBridge>()
            .map(|bridge| bridge.renderer_handle())
            .ok_or_else(|| {
                Error::InvalidOperation("renderer backend missing core bridge".to_string())
            })?;

        drop(backend_guard);

        let mut renderer_guard = handle
            .lock()
            .map_err(|_| Error::InvalidOperation("renderer handle poisoned".to_string()))?;
        f(&mut renderer_guard)
    }

    /// Backwards-compatible alias used by legacy call sites.
    pub fn with_global_mut<F, R>(ww3d: &Ww3dContext, f: F) -> RendererResult<R>
    where
        F: FnOnce(&mut Renderer) -> RendererResult<R>,
    {
        Self::with_active_mut(ww3d, f)
    }

    /// Prepare renderer state for a new frame.
    pub fn begin_frame(&mut self) -> RendererResult<()> {
        self.mesh_render_manager.reset_stats();
        self.frame_graph.begin_frame();
        self.pending_shadow_caster_submissions.clear();
        self.registered_mesh_models
            .retain(|_, model| model.strong_count() != 0);
        if !self.frame_uniform_arenas.is_empty() {
            self.frame_uniform_index =
                (self.frame_uniform_index + 1) % self.frame_uniform_arenas.len();
            self.frame_uniform_arenas[self.frame_uniform_index].reset();
        }
        // Arena-backed cached bind groups die with the arena reset above.
        self.mesh_render_manager.begin_frame_caches();
        Ok(())
    }

    /// Pause animation playback
    pub fn pause_animation(&mut self) {
        self.animation_coordinator.clock_mut().pause();
    }

    /// Resume animation playback
    pub fn resume_animation(&mut self) {
        self.animation_coordinator.clock_mut().resume();
    }

    /// Set animation playback speed (1.0 = normal, 2.0 = 2x speed)
    pub fn set_animation_speed(&mut self, speed: f32) {
        self.animation_coordinator.clock_mut().set_speed(speed);
    }

    /// Reset animation time to zero
    pub fn reset_animation(&mut self) {
        self.animation_coordinator.clock_mut().reset();
    }

    /// Get current animation elapsed time in seconds
    pub fn get_animation_time(&self) -> f32 {
        self.animation_coordinator.clock().elapsed_seconds()
    }

    /// Check if animation is playing
    pub fn is_animation_playing(&self) -> bool {
        self.animation_coordinator.clock().is_playing()
    }

    /// Load a shader from WGSL source code
    ///
    /// This creates a basic wgpu shader module from the provided WGSL source.
    /// For more advanced shader management with caching, use the pipeline_manager directly.
    pub fn load_shader(
        &mut self,
        source: &str,
        label: Option<&str>,
    ) -> Result<std::sync::Arc<ww3d_gpu::shader::Shader>, ww3d_gpu::GpuError> {
        // Create a wgpu shader module directly
        let _shader_module =
            self.gpu_device
                .device_arc()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label,
                    source: wgpu::ShaderSource::Wgsl(source.into()),
                });

        // Return a default WW3D shader instance
        // Note: This returns the WW3D fixed-function shader representation
        // For WGSL shaders, users should use the pipeline_manager directly
        Ok(std::sync::Arc::new(ww3d_gpu::shader::Shader::new()))
    }

    /// Create a render pipeline
    pub fn create_pipeline(
        &mut self,
        compiled_shader: std::sync::Arc<ww3d_gpu::shader::CompiledShader>,
        label: Option<&str>,
    ) -> Result<std::sync::Arc<ww3d_gpu::pipeline::RenderPipeline>, ww3d_gpu::GpuError> {
        self.pipeline_manager
            .create_basic_render_pipeline(compiled_shader, label)
    }

    /// Create a texture
    pub fn create_texture(
        &mut self,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
        label: Option<&str>,
    ) -> Result<std::sync::Arc<ww3d_gpu::texture::GpuTexture>, ww3d_gpu::GpuError> {
        self.texture_manager
            .create_texture_2d(width, height, format, usage, label)
    }

    /// Create a vertex buffer
    pub fn create_vertex_buffer(
        &mut self,
        size: u64,
        label: Option<&str>,
    ) -> Result<std::sync::Arc<ww3d_gpu::buffer::GpuBuffer>, ww3d_gpu::GpuError> {
        self.buffer_manager.create_vertex_buffer(size, label)
    }

    /// Create an index buffer
    pub fn create_index_buffer(
        &mut self,
        size: u64,
        label: Option<&str>,
    ) -> Result<std::sync::Arc<ww3d_gpu::buffer::GpuBuffer>, ww3d_gpu::GpuError> {
        self.buffer_manager.create_index_buffer(size, label)
    }

    /// Get GPU device reference
    pub fn gpu_device(&self) -> &std::sync::Arc<ww3d_gpu::device::GpuDevice> {
        &self.gpu_device
    }

    /// Get texture manager
    pub fn texture_manager(&self) -> &ww3d_gpu::texture::TextureManager {
        &self.texture_manager
    }

    /// Get buffer manager
    pub fn buffer_manager(&self) -> &ww3d_gpu::buffer::BufferManager {
        &self.buffer_manager
    }

    /// Install the host's archive-backed pass-texture resolver so W3D pass
    /// textures that carry only a name hydrate from the game's texture
    /// manager (C++ `WW3DAssetManager::Get_Texture` parity).
    pub fn set_pass_texture_provider(&mut self, provider: MeshPassTextureProvider) {
        self.mesh_render_manager.set_pass_texture_provider(provider);
    }

    /// Access swapchain state if the renderer has been wired to a surface.
    pub fn swapchain_state(&self) -> Option<&RendererSwapchainState> {
        self.swapchain_state.as_ref()
    }

    /// Mutably access swapchain state if one has been initialised.
    pub fn swapchain_state_mut(&mut self) -> Option<&mut RendererSwapchainState> {
        self.swapchain_state.as_mut()
    }

    /// Configure render targets for a surface-backed frame flow.
    pub fn configure_render_targets(
        &mut self,
        surface_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        size: (u32, u32),
    ) -> RendererResult<()> {
        let surface_config = make_surface_config(size, surface_format, wgpu::PresentMode::Fifo);
        self.synchronize_swapchain(None, &surface_config, depth_format, 1, false)
    }

    /// Ensure swapchain state matches the latest surface configuration.
    pub fn synchronize_swapchain(
        &mut self,
        surface: Option<Arc<wgpu::Surface<'static>>>,
        surface_config: &wgpu::SurfaceConfiguration,
        depth_format: Option<wgpu::TextureFormat>,
        msaa_samples: u32,
        hdr_enabled: bool,
    ) -> RendererResult<()> {
        let msaa_samples = msaa_samples.max(1);

        if let Some(state) = self.swapchain_state.as_mut() {
            let current_format = state.surface_config().format;
            if current_format == surface_config.format {
                state.set_surface(surface.as_ref().map(Arc::clone))?;
                state.set_msaa_samples(msaa_samples)?;
                state.set_depth_format(depth_format)?;
                state.resize((surface_config.width, surface_config.height))?;
                if state.hdr_enabled() != hdr_enabled {
                    state.set_hdr_enabled(hdr_enabled)?;
                }
                return Ok(());
            }
        }

        let formats = SwapchainFormatSet::new(surface_config.format);
        let new_state = RendererSwapchainState::new(
            self.gpu_device.clone(),
            surface,
            surface_config.clone(),
            formats,
            depth_format,
            msaa_samples,
            hdr_enabled,
        )?;
        self.swapchain_state = Some(new_state);
        Ok(())
    }

    /// Apply the camera's (tactical) viewport and matching scissor to `pass`.
    /// C++ dx8wrapper Set_Viewport is device state shared by every scene draw,
    /// so each scene pass must reuse the same rect for depth to line up.
    fn apply_camera_viewport(
        camera: Option<&rendering::camera_system::CameraClass>,
        pass: &mut wgpu::RenderPass<'_>,
        (aw, ah): (u32, u32),
    ) {
        let Some(camera) = camera else {
            return;
        };
        if aw == 0 || ah == 0 {
            return;
        }
        let vp = camera.get_viewport();
        let x0 = vp.min.x * aw as f32;
        let y0 = vp.min.y * ah as f32;
        let vw = ((vp.max.x - vp.min.x) * aw as f32).max(1.0);
        let vh = ((vp.max.y - vp.min.y) * ah as f32).max(1.0);
        pass.set_viewport(x0, y0, vw, vh, 0.0, 1.0);
        let sx = (x0 as u32).min(aw - 1);
        let sy = (y0 as u32).min(ah - 1);
        let sw = (vw as u32).clamp(1, aw - sx);
        let sh = (vh as u32).clamp(1, ah - sy);
        pass.set_scissor_rect(sx, sy, sw, sh);
    }

    /// Record the queued meshes into `frame`'s shared scene pass; with
    /// `clear_color` the frame starts a cleared scene pass here.
    fn record_mesh_flush(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
        clear_color: Option<wgpu::Color>,
        render_info: Option<&RendererRenderInfoClass>,
        frame_time: Option<AnimationFrameInput>,
    ) -> RendererResult<()> {
        self.mesh_render_manager.reset_stats();

        // Update animation frame and synchronize animation time
        let animation_input =
            frame_time.unwrap_or_else(|| AnimationFrameInput::from_delta(1.0 / 60.0));
        let animation_context = self.animation_coordinator.process_frame(animation_input);

        let mut info_owned;
        let info = if let Some(info) = render_info {
            // If render_info is provided externally, we use it as-is
            // (caller is responsible for animation time if needed)
            info
        } else {
            // Build render info and inject animation time
            info_owned = self.build_render_info()?;
            // Directly set animation time fields (they're public)
            info_owned.time = animation_context.elapsed_time;
            info_owned.frame_count = animation_context.frame_number as u64;
            &info_owned
        };

        let camera_pos = info.camera.get_position();
        let node = self.frame_graph.node_mut(FrameGraphPass::Main);
        let context = FrameGraphPassContext::from_render_info(FrameGraphPass::Main, info);
        node.set_context(context);
        let _static_flush_guard = self.renderer_3d.as_ref().map(|r| rendering::mesh_system::StaticSortManager::begin_flush(std::sync::Arc::clone(r)));
        let (prepared, mut non_mesh_static) = match self.early_flush.take() {
            Some(stashed) => stashed,
            None => {
                let non_mesh_static = node.ingest_static_sort_entries();
                let prepared = node.prepare(camera_pos);
                // A flush consumes its submissions; subsequent flushes draw
                // only newly admitted work, including meshes whose authored
                // level remains nonzero.
                node.reset();
                (prepared, non_mesh_static)
            }
        };
        self.pending_shadow_caster_submissions =
            Self::build_shadow_caster_submissions(&prepared.shadow_casters);
        let mut blended_and_decals = prepared.combined_translucent();
        blended_and_decals.extend(prepared.decals.iter().cloned());
        blended_and_decals.extend(prepared.static_sorted.iter().cloned());

        if self.frame_uniform_arenas.is_empty() {
            return Err(
                W3DError::NotInitialized("frame uniform arenas uninitialised".into()).into(),
            );
        }

        let frame_index = self.frame_uniform_index;
        assert!(
            frame_index < self.frame_uniform_arenas.len(),
            "frame uniform arena index out of range"
        );
        let arena = {
            let (_, tail) = self.frame_uniform_arenas.split_at_mut(frame_index);
            let (current, _) = tail
                .split_first_mut()
                .expect("frame uniform arena slice should not be empty");
            current
        };
        let mesh_manager = &mut self.mesh_render_manager;
        // C++ has no shadow map: W3D meshes are lit by ambient + lights only;
        // unit shadows are stencil volumes / projected decals drawn over the
        // frame (W3DShadowManager). The former live cascade (4 depth passes
        // and a PCF term in opaque.wgsl) is gone (renderer plan R9 / G8).

        // Enhanced surface detail resolves the shadow stencil with soft edges;
        // Classic keeps the single in-pass hard multiply.
        let soft_depth = frame.depth_view_arc().filter(|depth| {
            !prepared.shadow_casters.is_empty()
                && rendering::mesh_system::soft_shadow_edges(
                    info.camera.surface_detail,
                    depth.texture(),
                )
        });
        let size = frame.size();
        let render_pass = match clear_color {
            Some(color) => frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                color,
                depth: 1.0,
            }),
            None => frame.scene_pass(),
        };
        // C++ dx8wrapper::Set_Viewport parity: D3D applied the tactical
        // viewport as DEVICE state, so the terrain pre-scene draws and the
        // meshes rendered through the SAME pixel rect and their depth writes
        // lined up row-for-row. wgpu viewports are pass state, so the mesh
        // flush explicitly reuses the camera's (tactical) viewport here;
        // rendering full-attachment while the terrain writes a frac-height
        // sub-rect makes every mesh fragment compare against the WRONG ROW of
        // terrain depth (units vanish behind terrain). The scene pass cleared
        // the stencil when the frame opened it, so the shadow-volume counts
        // start at zero.
        Self::apply_camera_viewport(self.camera.as_ref(), render_pass, size);
        if let Some(depth) = soft_depth {
            let drawn = mesh_manager.render_opaque_and_shadow_stencil(
                render_pass,
                &prepared.opaque,
                &prepared.shadow_casters,
                info,
                arena,
            )?;
            if drawn {
                let (encoder, timing) = frame.encoder_with_timings();
                mesh_manager.resolve_soft_shadow_mask(encoder, &depth, timing);
                frame.set_scene_phase("shadow_composite_blended");
            }
            let render_pass = frame.scene_pass();
            Self::apply_camera_viewport(self.camera.as_ref(), render_pass, size);
            if drawn {
                mesh_manager.composite_soft_shadow(render_pass);
            }
            mesh_manager.render_blended_meshes(render_pass, &blended_and_decals, info, arena)?;
        } else {
            mesh_manager.render_pass_with_shadow_volumes(
                render_pass,
                &prepared.opaque,
                &prepared.shadow_casters,
                &blended_and_decals,
                info,
                arena,
            )?;
        }

        for render_obj in non_mesh_static.drain(..) {
            render_obj.render(info)?;
        }
        if let Some(r3d) = self.renderer_3d.as_ref() { rendering::mesh_system::StaticSortManager::flush_static_sort_list(r3d); }
        self.mesh_render_manager.clear_indirect_plan();
        Ok(())
    }

    /// Replay the installed meshes' authored coverage into the occlusion
    /// stencil after scene depth is complete, without writing color or depth.
    pub fn render_occlusion_mask<'mesh>(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
        meshes: impl IntoIterator<Item = &'mesh Arc<rendering::mesh_system::MeshClass>>,
        layer: rendering::wgpu_renderer::wgpu_pipeline_manager::OcclusionMaskLayer,
    ) -> RendererResult<()> {
        if !self.mesh_render_manager.stencil_available() {
            return Ok(());
        }
        let mut info = self.build_render_info()?;
        info.time = frame.timing.total_seconds();
        // scene_pass() resets viewport and scissor on every call. Keep
        // this borrow through the draw so the mask matches scene depth.
        let size = frame.size();
        let pass = frame.scene_pass();
        Self::apply_camera_viewport(Some(&info.camera), pass, size);
        let arena = &mut self.frame_uniform_arenas[self.frame_uniform_index];
        let result = self.mesh_render_manager.record_occlusion_meshes(
            pass, meshes, &info, arena, layer,
        );
        // No per-call arena flush: the frame flushes once before its single
        // submit. Hundreds of occlusion chunks per frame otherwise each cost
        // a transient Metal staging buffer per `write_buffer`.
        result?;
        Ok(())
    }

    /// Mark a narrow exterior stroke around the union of the selected meshes.
    /// Offset clip coordinates after projection so zoom never changes its width.
    pub fn render_selection_edge(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
        meshes: &[Arc<rendering::mesh_system::MeshClass>],
    ) -> RendererResult<()> {
        use rendering::wgpu_renderer::wgpu_pipeline_manager::OcclusionMaskLayer;
        if meshes.is_empty() || !self.mesh_render_manager.stencil_available() {
            return Ok(());
        }
        let mut info = self.build_render_info()?;
        info.time = frame.timing.total_seconds();
        let (width, height) = frame.size();
        let viewport = info.viewport.max - info.viewport.min;
        let radius = (height as f32 / 780.0).clamp(1.0, 2.5);
        let dx = 2.0 * radius / (viewport.x * width as f32).max(1.0);
        let dy = 2.0 * radius / (viewport.y * height as f32).max(1.0);
        let projection = info.camera.get_cached_projection_matrix();
        // scene_pass() resets viewport and scissor on every call. Keep
        // this borrow through the draw so the mask matches scene depth.
        let size = frame.size();
        let pass = frame.scene_pass();
        Self::apply_camera_viewport(Some(&info.camera), pass, size);
        let arena = &mut self.frame_uniform_arenas[self.frame_uniform_index];
        // Subtract the entire silhouette. A depth-equal replay can leave holes
        // where a moving mesh differs from the batched scene by even one ULP.
        // Only the offset strokes need to test visibility against the scene.
        self.mesh_render_manager.record_occlusion_meshes(
            pass, meshes, &info, arena, OcclusionMaskLayer::SelectionInterior,
        )?;
        for (x, y) in [(dx, 0.0), (-dx, 0.0), (0.0, dy), (0.0, -dy)] {
            let shift = glam::Mat4::from_translation(glam::Vec3::new(x, y, 0.0));
            Arc::make_mut(&mut info.camera).set_projection_matrix(shift * projection);
            self.mesh_render_manager.record_occlusion_meshes(
                pass, meshes, &info, arena, OcclusionMaskLayer::SelectionEdge,
            )?;
        }
        Ok(())
    }

    /// Upload every byte staged in this frame's uniform arena. The frame's
    /// passes all execute after its single `queue.submit`, and every
    /// `write_buffer` queued before that submit lands first, so one flush at
    /// the end of the frame covers every allocation the frame made.
    pub fn flush_active_frame_uniforms(&mut self) {
        if self.frame_uniform_arenas.is_empty() {
            return;
        }
        let index = self.frame_uniform_index.min(self.frame_uniform_arenas.len() - 1);
        let gpu = self.gpu_device.clone();
        self.frame_uniform_arenas[index].flush(gpu.as_ref());
    }

    /// Prepare the frame-graph queues early, plan GPU-indirect batches over
    /// the ordered opaque list, and record the frustum-culling compute pass
    /// into the frame encoder BEFORE any scene pass opens (Metal TBDR: the
    /// scene pass must not split). The mesh flush reuses the stashed queues,
    /// so instance ordering is exactly what the plan was built from. Called
    /// once per frame before the frame schedule runs; direct render callers
    /// that skip it simply draw through the direct path.
    pub fn prepare_indirect_frame(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
    ) -> RendererResult<()> {
        // A mesh flush abandoned on an error frame must never leak stale
        // queues into this frame's ordering or the next frame's flush.
        self.early_flush = None;
        self.mesh_render_manager.clear_indirect_plan();
        let mut info = self.build_render_info()?;
        info.time = frame.timing.total_seconds();
        let camera_pos = info.camera.get_position();
        let view_proj = info.camera.get_cached_view_projection_matrix();
        let (prepared, non_mesh_static) = {
            let node = self.frame_graph.node_mut(FrameGraphPass::Main);
            let context = FrameGraphPassContext::from_render_info(FrameGraphPass::Main, &info);
            node.set_context(context);
            let _static_flush_guard = self.renderer_3d.as_ref().map(|r| rendering::mesh_system::StaticSortManager::begin_flush(std::sync::Arc::clone(r)));
            let non_mesh_static = node.ingest_static_sort_entries();
            let prepared = node.prepare(camera_pos);
            node.reset();
            (prepared, non_mesh_static)
        };
        {
            let encoder = frame.encoder();
            self.mesh_render_manager.prepare_indirect_frame(
                &prepared.opaque,
                &view_proj,
                encoder,
            );
        }
        self.early_flush = Some((prepared, non_mesh_static));
        Ok(())
    }

    /// Render the queued meshes using the engine frame lifecycle.
    pub fn render_frame(
        &mut self,
        frame: &mut ww3d_engine::RenderFrame,
        clear_color: Option<wgpu::Color>,
        render_info: Option<&RendererRenderInfoClass>,
    ) -> RendererResult<()> {
        let timing = frame.timing;
        let animation_input = AnimationFrameInput::new(
            timing.delta_seconds(),
            Some(timing.total_seconds()),
            Some(timing.frame_number),
        );
        self.record_mesh_flush(frame, clear_color, render_info, Some(animation_input))
    }

    /// Record this renderer's sorted translucent batches (C++
    /// `SortingRendererClass::Flush`) into `frame` with loaded attachments.
    pub fn render_sorted_frame(&mut self, frame: &mut ww3d_engine::RenderFrame) -> RendererResult<()> {
        if self.mesh_render_manager.sorted_batch_count() == 0 {
            return Ok(());
        }
        let size = frame.size();
        let sort_pass = frame.scene_pass();
        // The sorting flush draws through the same tactical viewport as
        // the mesh flush (it used to cover the full attachment).
        Self::apply_camera_viewport(self.camera.as_ref(), sort_pass, size);
        self.mesh_render_manager.flush_sorted(sort_pass);
        Ok(())
    }

    /// Prepare a mesh without extending its lifetime. C++ MeshModelClass's
    /// destructor unregisters its renderer resources (meshmdl.cpp:68-74);
    /// dead registrations and preparations retire at the next frame boundary.
    pub fn register_mesh(
        &mut self,
        mesh_model: std::sync::Arc<rendering::mesh_system::MeshModelClass>,
    ) -> RendererResult<()> {
        let key = std::sync::Arc::as_ptr(&mesh_model) as usize;
        let owner = std::sync::Arc::downgrade(&mesh_model);
        if self
            .registered_mesh_models
            .get(&key)
            .is_some_and(|registered| std::sync::Weak::ptr_eq(registered, &owner))
        {
            return Ok(());
        }

        self.mesh_render_manager.ensure_model(&mesh_model)?;
        let sorting = match self.renderer_3d.as_ref() {
            Some(r3d) => rendering::mesh_system::DX8FVFCategoryContainer::sorting_for_mesh(
                r3d,
                mesh_model.flags,
                mesh_model.sort_level,
            ),
            None => false,
        };
        self.mesh_render_manager.ensure_sorting_container(sorting);
        self.registered_mesh_models.insert(key, owner);

        Ok(())
    }

    /// Queue the original mesh handle on this renderer. Authored static-sort levels
    /// defer to its static list, then flush once in descending level/FIFO order
    /// (C++ mesh.cpp:572-592, static_sort_list.cpp:36-57).
    pub fn queue_mesh(
        &mut self,
        mesh: std::sync::Arc<rendering::mesh_system::MeshClass>,
    ) -> RendererResult<()> {
        self.queue_mesh_with_shadow(mesh, false)
    }

    /// Queue a mesh; `casts_volume_shadow` also makes it a stencil shadow
    /// volume caster (its object's template has `Shadow = SHADOW_VOLUME`).
    pub fn queue_mesh_with_shadow(
        &mut self,
        mesh: std::sync::Arc<rendering::mesh_system::MeshClass>,
        casts_volume_shadow: bool,
    ) -> RendererResult<()> {
        if !mesh.is_not_hidden_at_all() || mesh.is_disabled_by_debugger {
            return Ok(());
        }
        if let Some(model) = &mesh.model {
            self.register_mesh(model.clone())?;
        }
        let queue = if mesh.is_alpha() {
            FrameGraphQueue::Alpha
        } else {
            FrameGraphQueue::Opaque
        };


        let deferred = self.renderer_3d.as_ref().is_some_and(|runtime| {
            rendering::mesh_system::StaticSortManager::try_add_mesh(runtime, &mesh)
        });
        if !deferred {
            self.frame_graph.node_mut(FrameGraphPass::Main).submit_mesh(
                Arc::clone(&mesh),
                Some(queue),
                None,
            );
        }
        if casts_volume_shadow {
            self.queue_shadow_caster(mesh);
        }
        Ok(())
    }

    /// Alternate color passes can share the stencil silhouette without
    /// submitting the original textured model to the opaque pass.
    pub fn queue_shadow_caster(&mut self, mesh: std::sync::Arc<rendering::mesh_system::MeshClass>) {
        if mesh.is_not_hidden_at_all() && !mesh.is_disabled_by_debugger && mesh.has_opaque_shadow_geometry() {
            self.frame_graph.node_mut(FrameGraphPass::Main).submit_mesh(
                mesh,
                Some(FrameGraphQueue::ShadowCaster),
                None,
            );
        }
    }

    /// Queue a decal mesh to be rendered with decal-specific settings
    pub fn queue_decal_mesh(
        &mut self,
        mesh: std::sync::Arc<rendering::mesh_system::MeshClass>,
    ) -> RendererResult<()> {
        if let Some(model) = &mesh.model {
            self.register_mesh(model.clone())?;
        }
        self.frame_graph.node_mut(FrameGraphPass::Main).submit_mesh(
            mesh,
            Some(FrameGraphQueue::Decal),
            None,
        );
        Ok(())
    }

    /// Set camera for rendering
    pub fn set_camera(&mut self, camera: rendering::camera_system::CameraClass) {
        self.camera = Some(camera);
    }

    /// Enable or disable lighting
    pub fn enable_lighting(&mut self, enable: bool) {
        self.enable_lighting = enable;
    }

    pub fn set_light_environment(&mut self, environment: Option<LightEnvironmentClass>) {
        self.light_environment = environment;
    }

    /// Apply a map-authored ARGB shadow color (`WorldHeightMap.cpp:822-827`).
    pub fn set_shadow_color_argb(&mut self, argb: u32) {
        self.mesh_render_manager.set_shadow_color_argb(argb);
    }

    /// Replace the projected-shroud resource for the current frozen
    /// presentation frame. `None` explicitly releases an earlier map's
    /// binding before any mesh draw can observe it.
    pub fn set_projected_shroud(
        &mut self,
        projected_shroud: Option<rendering::projected_shroud::FrozenProjectedShroudTexture>,
    ) {
        self.mesh_render_manager
            .set_projected_shroud(projected_shroud);
    }

    #[inline]
    pub fn projected_shroud_projection(
        &self,
    ) -> Option<rendering::projected_shroud::ProjectedShroudProjection> {
        self.mesh_render_manager.projected_shroud_projection()
    }

    /// Add a decal mesh to the render list
    /// Equivalent to C++ Add_To_Render_List for decals
    pub fn add_decal_mesh_to_render_list(
        &mut self,
        decal_mesh: std::sync::Arc<rendering::mesh_system::MeshClass>,
    ) -> RendererResult<()> {
        self.queue_decal_mesh(decal_mesh)
    }

    /// Retrieve the current frame mesh rendering statistics
    pub fn mesh_stats(&self) -> &rendering::mesh_system::MeshRenderStats {
        self.mesh_render_manager.get_stats()
    }

    /// Drain any attachments generated during the previous frame.
    pub fn take_pending_attachments(&mut self) -> Vec<AttachmentRecord> {
        std::mem::take(&mut self.pending_attachments)
    }

    /// Snapshot the most recently prepared shadow-caster submissions.
    pub fn shadow_caster_submissions(&self) -> &[ShadowCasterSubmission] {
        &self.pending_shadow_caster_submissions
    }

    /// Drain the most recently prepared shadow-caster submissions.
    pub fn take_pending_shadow_caster_submissions(&mut self) -> Vec<ShadowCasterSubmission> {
        std::mem::take(&mut self.pending_shadow_caster_submissions)
    }

    fn build_shadow_caster_submissions(
        meshes: &[std::sync::Arc<rendering::mesh_system::MeshClass>],
    ) -> Vec<ShadowCasterSubmission> {
        meshes
            .iter()
            .filter_map(|mesh| Self::shadow_submission_for_mesh(mesh.as_ref()))
            .collect()
    }

    fn shadow_submission_for_mesh(
        mesh: &rendering::mesh_system::MeshClass,
    ) -> Option<ShadowCasterSubmission> {
        if mesh.is_hidden || mesh.is_animation_hidden || mesh.is_decal_instance {
            return None;
        }

        if let Some(model) = &mesh.model {
            if model.index_count > 0 {
                return Some(ShadowCasterSubmission::indexed_triangles(model.index_count));
            }
            if model.vertex_count > 0 {
                return Some(ShadowCasterSubmission::triangles(model.vertex_count));
            }
            if !model.triangles.is_empty() {
                return Some(ShadowCasterSubmission::triangles(
                    (model.triangles.len() as u32).saturating_mul(3),
                ));
            }
        }

        let fallback_vertices = mesh.get_num_polys().saturating_mul(3);
        if fallback_vertices > 0 {
            Some(ShadowCasterSubmission::triangles(fallback_vertices))
        } else {
            None
        }
    }

    fn build_render_info(&self) -> RendererResult<RendererRenderInfoClass> {
        let camera = self.camera.as_ref().ok_or_else(|| {
            ww3d_core::errors::W3DError::NotInitialized("Renderer camera not set".to_string())
        })?;
        let mut render_info = RendererRenderInfoClass::new(Arc::new(camera.clone()));
        render_info.viewport = *camera.get_viewport();
        render_info.ww3d = self.ww3d.clone();
        if let Some(environment) = self.light_environment.clone() {
            render_info.set_lighting_environment(environment);
        }
        if !self.enable_lighting {
            render_info
                .override_flags
                .insert(RenderInfoOverrideFlags::ADDITIONAL_PASSES_ONLY);
        }
        Ok(render_info)
    }
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[test]
    fn test_renderer_creation() {
        // Note: This test requires a mock or real GPU device
        // For now, just test the struct exists
        // let renderer = Renderer::new(gpu_device);
        // assert!(renderer.gpu_device().is_some());
    }

    #[test]
    fn shadow_submission_prefers_indexed_geometry() {
        let mut mesh = rendering::mesh_system::MeshClass::new();
        let mut model = rendering::mesh_system::MeshModelClass::new("indexed");
        model.index_count = 36;
        model.vertex_count = 24;
        mesh.model = Some(Arc::new(model));

        let submission = Renderer::shadow_submission_for_mesh(&mesh).expect("submission");
        assert!(matches!(
            submission.primitive,
            crate::rendering::shadow_system::shadow_map::ShadowCasterPrimitive::Indexed {
                index_count: 36,
                ..
            }
        ));
    }

    #[test]
    fn shadow_submission_falls_back_to_vertex_geometry() {
        let mut mesh = rendering::mesh_system::MeshClass::new();
        let mut model = rendering::mesh_system::MeshModelClass::new("vertex");
        model.index_count = 0;
        model.vertex_count = 18;
        mesh.model = Some(Arc::new(model));

        let submission = Renderer::shadow_submission_for_mesh(&mesh).expect("submission");
        assert!(matches!(
            submission.primitive,
            crate::rendering::shadow_system::shadow_map::ShadowCasterPrimitive::NonIndexed {
                vertex_count: 18,
                ..
            }
        ));
    }

    #[test]
    fn shadow_submission_skips_hidden_or_decal_meshes() {
        let mut hidden = rendering::mesh_system::MeshClass::new();
        hidden.is_hidden = true;
        hidden.model = Some(Arc::new(rendering::mesh_system::MeshModelClass::new(
            "hidden",
        )));
        assert!(Renderer::shadow_submission_for_mesh(&hidden).is_none());

        let mut decal = rendering::mesh_system::MeshClass::new();
        let mut model = rendering::mesh_system::MeshModelClass::new("decal");
        model.index_count = 6;
        decal.model = Some(Arc::new(model));
        decal.is_decal_instance = true;
        assert!(Renderer::shadow_submission_for_mesh(&decal).is_none());
    }
}
