//! Drawable Draw Pipeline — bridges DrawSubmissions from the RenderBridge into wgpu draw calls.
//!
//! Follows the same pattern as `effects/particle_renderer.rs`:
//! - Owns wgpu render pipelines (opaque + transparent)
//! - Owns camera and per-object uniform buffers + bind groups
//! - Maintains a mesh cache mapping model names to vertex/index buffers
//!
//! Usage: `DrawableDrawPipeline::record_draw()` is called from
//! `DrawableManager::render_pass_through()` after the drawable iteration loop
//! populates the RenderBridge with DrawSubmissions.

use bytemuck::{Pod, Zeroable};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use wgpu::util::DeviceExt;

use crate::render_bridge::{self, DrainedDrawSubmission, DrawableId};

// ---------------------------------------------------------------------------
// Vertex / Uniform layouts
// ---------------------------------------------------------------------------

/// Vertex format matching `W3DVertex` subset used by the forward pipeline.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl MeshVertex {
    fn new(pos: [f32; 3], nrm: [f32; 3], uv: [f32; 2]) -> Self {
        Self {
            position: pos,
            normal: nrm,
            uv,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_render_state_keeps_drawable_texture_visible() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            object_color_tint(&render_bridge::RenderStateOverrides::default()),
            [1.0, 1.0, 1.0, 1.0]
        );
    }

    #[test]
    fn render_state_tint_combines_construction_damage_and_emissive() {
        crate::test_support::ensure_ambient_host();
        let mut state = render_bridge::RenderStateOverrides::default();
        state.construction_tint = Some([0.5, 0.6, 0.7]);
        state.damage_overlay = 0.5;
        state.emissive_tint = [0.1, 0.0, 0.2];

        let tint = object_color_tint(&state);
        assert!((tint[0] - 0.5125).abs() < 0.0001);
        assert!((tint[1] - 0.495).abs() < 0.0001);
        assert!((tint[2] - 0.7775).abs() < 0.0001);
        assert_eq!(tint[3], 1.0);
    }

    #[test]
    fn drawable_texture_resolvers_keep_their_captured_owner_and_stay_lazy() {
        crate::test_support::ensure_ambient_host();
        use std::sync::atomic::{AtomicUsize, Ordering};

        let calls_a = Arc::new(AtomicUsize::new(0));
        let calls_b = Arc::new(AtomicUsize::new(0));
        let owner_a = Arc::clone(&calls_a);
        let owner_b = Arc::clone(&calls_b);
        let mut first = DrawableTextureResolver::default();
        let mut second = DrawableTextureResolver::default();
        first.set_provider(Some(Arc::new(move |name| {
            owner_a.fetch_add(1, Ordering::SeqCst);
            Some(DecodedTexturePixels {
                rgba: vec![1, 2, 3, 4],
                width: name.len() as u32,
                height: 1,
            })
        })));
        second.set_provider(Some(Arc::new(move |name| {
            owner_b.fetch_add(1, Ordering::SeqCst);
            Some(DecodedTexturePixels {
                rgba: vec![5, 6, 7, 8],
                width: (name.len() + 1) as u32,
                height: 1,
            })
        })));

        assert_eq!(calls_a.load(Ordering::SeqCst), 0);
        assert_eq!(calls_b.load(Ordering::SeqCst), 0);
        assert_eq!(first.resolve("skin.tga").unwrap().rgba, vec![1, 2, 3, 4]);
        assert_eq!(calls_a.load(Ordering::SeqCst), 1);
        assert_eq!(calls_b.load(Ordering::SeqCst), 0);
        assert_eq!(second.resolve("skin.tga").unwrap().rgba, vec![5, 6, 7, 8]);
        assert_eq!(calls_a.load(Ordering::SeqCst), 1);
        assert_eq!(calls_b.load(Ordering::SeqCst), 1);
    }
}

/// Camera uniform buffer (view-projection matrix).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct CameraUniforms {
    pub view_proj: [[f32; 4]; 4],
}

/// Per-object uniform buffer (world transform + tint + opacity).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ObjectUniforms {
    pub world: [[f32; 4]; 4],
    pub color_tint: [f32; 4],
    pub opacity: f32,
    pub _pad0: u32,
    pub _pad1: u32,
    pub _pad2: u32,
}

// ---------------------------------------------------------------------------
// Mesh buffer cache entry
// ---------------------------------------------------------------------------

pub(crate) struct MeshTextureRange {
    pub indices: std::ops::Range<u32>,
    pub texture: Option<String>,
}

#[derive(Clone)]
struct MeshBuffers {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    draws: Arc<[MeshTextureRange]>,
}

fn object_color_tint(state: &render_bridge::RenderStateOverrides) -> [f32; 4] {
    let mut rgb = state.construction_tint.unwrap_or([1.0, 1.0, 1.0]);

    if state.apply_night_map {
        rgb = [rgb[0] * 0.82, rgb[1] * 0.88, rgb[2]];
    }
    if state.apply_snow_map {
        rgb = [
            (rgb[0] * 1.08).min(1.0),
            (rgb[1] * 1.08).min(1.0),
            (rgb[2] * 1.12).min(1.0),
        ];
    }
    if state.damage_overlay > 0.0 {
        let damage_scale = (1.0 - state.damage_overlay.clamp(0.0, 1.0) * 0.35).max(0.0);
        rgb = [
            rgb[0] * damage_scale,
            rgb[1] * damage_scale,
            rgb[2] * damage_scale,
        ];
    }

    rgb = [
        (rgb[0] + state.emissive_tint[0]).clamp(0.0, 1.0),
        (rgb[1] + state.emissive_tint[1]).clamp(0.0, 1.0),
        (rgb[2] + state.emissive_tint[2]).clamp(0.0, 1.0),
    ];

    [rgb[0], rgb[1], rgb[2], 1.0]
}

/// Decoded RGBA8 pixels the host archive provider hands the legacy lane.
#[derive(Debug, Clone)]
pub struct DecodedTexturePixels {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Host-side resolver for authored W3D texture names (archive-backed).
pub type DrawableTextureProvider = Arc<dyn Fn(&str) -> Option<DecodedTexturePixels> + Send + Sync>;

#[derive(Default)]
struct DrawableTextureResolver {
    provider: Option<DrawableTextureProvider>,
}

impl DrawableTextureResolver {
    fn set_provider(&mut self, provider: Option<DrawableTextureProvider>) {
        self.provider = provider;
    }

    fn resolve(&self, name: &str) -> Option<DecodedTexturePixels> {
        (self.provider.as_ref()?)(name)
    }
}

/// Main pipeline struct for rendering drawable geometry via wgpu.
pub struct DrawableDrawPipeline {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,

    // Pipelines
    opaque_pipeline: wgpu::RenderPipeline,
    transparent_pipeline: wgpu::RenderPipeline,

    // Camera
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,

    // Per-object (updated before each draw call)
    object_buffer: wgpu::Buffer,
    object_bind_group: wgpu::BindGroup,

    // Bind group layouts (kept for pipeline creation reference)
    _camera_bgl: wgpu::BindGroupLayout,
    _object_bgl: wgpu::BindGroupLayout,
    texture_bgl: wgpu::BindGroupLayout,

    // Mesh cache
    mesh_cache: HashMap<String, MeshBuffers>,
    texture_bind_groups: HashMap<String, wgpu::BindGroup>,
    default_texture_bind_group: wgpu::BindGroup,
    texture_sampler: wgpu::Sampler,
    /// Names the archive provider could not resolve — warn-once set.
    failed_textures: HashSet<String>,
    texture_resolver: DrawableTextureResolver,
}

#[cfg(target_arch = "wasm32")]
// SAFETY: wasm32-only. The `Arc<wgpu::Device>`/`Arc<wgpu::Queue>` and every
// pipeline/buffer/bind-group field are `Rc`-backed on the web backend and
// therefore `!Send` by default. wasm32-unknown-unknown has no threads, so the
// handles can never move between threads; the impl only lets
// `DrawableDrawPipeline` live in `Send`/`Sync` containers.
unsafe impl Send for DrawableDrawPipeline {}
#[cfg(target_arch = "wasm32")]
// SAFETY: same wasm32-only scope: no threads exist on this target, so `&Self`
// is never accessed concurrently and the handles' `!Sync` default is
// unreachable.
unsafe impl Sync for DrawableDrawPipeline {}

impl DrawableDrawPipeline {
    /// Create the pipeline. Call once at startup with the graphics device/queue.
    pub fn new(
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        surface_format: wgpu::TextureFormat,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        // --- Camera bind group ---
        let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Drawable Camera BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Drawable Camera UB"),
            size: std::mem::size_of::<CameraUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Drawable Camera BG"),
            layout: &camera_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        // --- Per-object bind group ---
        let object_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Drawable Object BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let object_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Drawable Object UB"),
            size: std::mem::size_of::<ObjectUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let object_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Drawable Object BG"),
            layout: &object_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: object_buffer.as_entire_binding(),
            }],
        });

        // --- Texture bind group ---
        let texture_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Drawable Texture BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Drawable Texture Sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let default_texture = Self::create_solid_texture(&device, &queue, [255, 255, 255, 255]);
        let default_texture_bind_group =
            Self::create_texture_bind_group(&device, &texture_bgl, &sampler, &default_texture);

        // --- Pipeline layout ---
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Drawable Pipeline Layout"),
            bind_group_layouts: &[Some(&camera_bgl), Some(&object_bgl), Some(&texture_bgl)],
            immediate_size: 0,
        });

        // --- Shaders ---
        let vertex_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Drawable Mesh Vertex"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh_vertex.wgsl").into()),
        });

        let opaque_fragment = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Drawable Mesh Opaque"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh_opaque.wgsl").into()),
        });

        let transparent_fragment = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Drawable Mesh Transparent"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh_transparent.wgsl").into()),
        });

        // --- Vertex buffer layout ---
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                // position
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                // normal
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 12,
                    shader_location: 1,
                },
                // uv
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 24,
                    shader_location: 2,
                },
                // color
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 3,
                },
            ],
        };

        let depth_stencil = wgpu::DepthStencilState {
            format: ww3d_gpu::SCENE_DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };

        // --- Opaque pipeline ---
        let opaque_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Drawable Opaque Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vertex_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &opaque_fragment,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: None, // opaque, no blending
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(depth_stencil.clone()),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // C++ MissingTexture parity (missingtexture.cpp:60-98): the legacy
        // lane's last-resort texture is bright MAGENTA, never white — a white
        // fallback masquerades as an untextured unit instead of a failure.
        let default_texture = Self::create_solid_texture(&device, &queue, [255, 0, 255, 255]);
        let default_texture_bind_group =
            Self::create_texture_bind_group(&device, &texture_bgl, &sampler, &default_texture);
        let transparent_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Drawable Transparent Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vertex_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &transparent_fragment,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None, // no cull for transparent
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                depth_write_enabled: Some(false), // transparent objects don't write depth
                ..depth_stencil
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            device,
            queue,
            opaque_pipeline,
            transparent_pipeline,
            camera_buffer,
            camera_bind_group,
            object_buffer,
            object_bind_group,
            _camera_bgl: camera_bgl,
            _object_bgl: object_bgl,
            texture_bgl,
            mesh_cache: HashMap::new(),
            texture_bind_groups: HashMap::new(),
            default_texture_bind_group,
            texture_sampler: sampler,
            failed_textures: HashSet::new(),
            texture_resolver: DrawableTextureResolver::default(),
        })
    }

    /// Update the camera uniform (view-projection matrix).
    pub fn update_camera(&self, view: &glam::Mat4, proj: &glam::Mat4) {
        let view_proj = (*proj * *view).to_cols_array_2d();
        let uniforms = CameraUniforms { view_proj };
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&[uniforms]));
    }


    /// Flush and draw submissions from the receiving client's bridge.
    pub fn record_draw_with_bridge(
        &mut self,
        pass: &mut wgpu::RenderPass,
        bridge: &mut crate::render_bridge::RenderBridge,
    ) {
        bridge.flush_for_drawable_pipeline(self);
        let submissions = bridge.drain_scene_submissions();
        self.record_submissions(pass, submissions);
    }

    fn record_submissions(
        &mut self,
        pass: &mut wgpu::RenderPass,
        submissions: Vec<DrainedDrawSubmission>,
    ) {
        if submissions.is_empty() {
            return;
        }

        // 2. Set the camera bind group (shared for all draws)
        pass.set_bind_group(0, &self.camera_bind_group, &[]);
        pass.set_bind_group(1, &self.object_bind_group, &[]);

        let mut draw_calls = 0u32;

        // 3. Opaque pass (front-to-back, already sorted by RenderBridge)
        let opaque: Vec<_> = submissions
            .iter()
            .filter(|drained| !drained.is_transparent)
            .collect();

        if !opaque.is_empty() {
            pass.set_pipeline(&self.opaque_pipeline);
            for drained in &opaque {
                self.draw_submission(pass, drained);
                draw_calls += 1;
            }
        }

        // 4. Transparent pass (back-to-front, already sorted by RenderBridge)
        let transparent: Vec<_> = submissions
            .iter()
            .filter(|drained| drained.is_transparent)
            .collect();

        if !transparent.is_empty() {
            pass.set_pipeline(&self.transparent_pipeline);
            for drained in &transparent {
                self.draw_submission(pass, drained);
                draw_calls += 1;
            }
        }

        let _ = draw_calls; // available for stats if needed
    }

    /// Draw a single DrawSubmission.
    fn draw_submission(&mut self, pass: &mut wgpu::RenderPass, drained: &DrainedDrawSubmission) {
        let submission = &drained.submission;
        // Update per-object uniform
        let color_tint = object_color_tint(&submission.render_state);

        let object_uniforms = ObjectUniforms {
            world: submission.world_transform.to_cols_array_2d(),
            color_tint,
            opacity: submission.render_state.opacity.clamp(0.0, 1.0),
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
        self.queue.write_buffer(
            &self.object_buffer,
            0,
            bytemuck::cast_slice(&[object_uniforms]),
        );

        // TODO: We should wait for the uniform write to complete via a submission.
        // For now this works because the queue writes are ordered relative to submits.

        let key = submission.model_name.to_lowercase();
        // Clone the cheap Arc buffer handles out so the lazy texture resolve
        // below can take &mut self while the mesh cache stays borrowed.
        let Some(mesh) = self.mesh_cache.get(&key).cloned() else {
            return;
        };
        pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
        pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        for draw in mesh.draws.iter() {
            let texture_bind_group = match draw.texture.as_deref() {
                Some(name) => {
                    self.ensure_texture_bind_group(name);
                    self.texture_bind_groups
                        .get(&name.trim().to_lowercase())
                        .unwrap_or(&self.default_texture_bind_group)
                }
                None => &self.default_texture_bind_group,
            };
            pass.set_bind_group(2, texture_bind_group, &[]);
            pass.draw_indexed(draw.indices.clone(), 0, 0..1);
        }
    }

    /// Resolve one authored texture through the host archive provider on first
    /// use, then cache the bind group. Unresolvable names warn exactly once
    /// (`MISSING_ASSET:<name>`) and fall back to the magenta default — the
    /// legacy lane never reverts to a white bind.
    fn ensure_texture_bind_group(&mut self, name: &str) {
        let key = name.trim().to_lowercase();
        if key.is_empty()
            || self.texture_bind_groups.contains_key(&key)
            || self.failed_textures.contains(&key)
        {
            return;
        }
        let pixels = self.texture_resolver.resolve(name);
        match pixels {
            Some(pixels) => {
                if !self.upload_texture_pixels(&key, &pixels) {
                    self.failed_textures.insert(key.clone());
                    log::warn!(
                        "MISSING_ASSET:{name} (drawable lane texture upload failed; magenta fallback)"
                    );
                }
            }
            None => {
                self.failed_textures.insert(key.clone());
                log::warn!(
                    "MISSING_ASSET:{name} (drawable lane texture unresolved; magenta fallback)"
                );
            }
        }
    }

    /// Bind the archive resolver to this drawable pipeline instance. The
    /// resolver remains lazy and is invoked only on the first visible use.
    pub fn set_texture_provider(&mut self, provider: Option<DrawableTextureProvider>) {
        self.texture_resolver.set_provider(provider);
        self.texture_bind_groups.clear();
        self.failed_textures.clear();
    }

    /// Upload decoded RGBA8 pixels as `Rgba8Unorm` (gamma-space, renderer
    /// plan R8) and cache the resulting bind group under `key`.
    pub(crate) fn upload_texture_pixels(
        &mut self,
        key: &str,
        pixels: &DecodedTexturePixels,
    ) -> bool {
        self.upload_texture_aliases(&[key], pixels)
    }

    pub(crate) fn upload_texture_aliases(
        &mut self,
        keys: &[&str],
        pixels: &DecodedTexturePixels,
    ) -> bool {
        let Some(key) = keys.first() else {
            return false;
        };
        if pixels.rgba.is_empty() || pixels.width == 0 || pixels.height == 0 {
            return false;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&format!("Drawable Lane Texture: {key}")),
            size: wgpu::Extent3d {
                width: pixels.width,
                height: pixels.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixels.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * pixels.width),
                rows_per_image: Some(pixels.height),
            },
            wgpu::Extent3d {
                width: pixels.width,
                height: pixels.height,
                depth_or_array_layers: 1,
            },
        );
        let bind_group = Self::create_texture_bind_group(
            &self.device,
            &self.texture_bgl,
            &self.texture_sampler,
            &texture,
        );
        for key in keys {
            self.texture_bind_groups.insert(key.to_lowercase(), bind_group.clone());
        }
        true
    }

    /// Insert a mesh into the cache. Call during asset loading.
    pub fn insert_mesh(&mut self, model_name: &str, vertices: Vec<MeshVertex>, indices: Vec<u32>) {
        self.insert_mesh_with_texture(model_name, vertices, indices, None);
    }

    pub fn insert_mesh_with_texture(
        &mut self,
        model_name: &str,
        vertices: Vec<MeshVertex>,
        indices: Vec<u32>,
        texture_name: Option<String>,
    ) {
        if !self.has_mesh(model_name) {
            self.replace_mesh_with_materials(
                &[model_name],
                &vertices,
                &indices,
                Arc::from([MeshTextureRange {
                    indices: 0..indices.len() as u32,
                    texture: texture_name,
                }]),
            );
        }
    }

    pub(crate) fn replace_mesh_with_materials(
        &mut self,
        names: &[&str],
        vertices: &[MeshVertex],
        indices: &[u32],
        draws: Arc<[MeshTextureRange]>,
    ) {
        if vertices.is_empty() || indices.is_empty() {
            return;
        }
        let Some(model_name) = names.first() else {
            return;
        };

        let vertex_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&format!("Drawable Mesh VB: {}", model_name)),
                contents: bytemuck::cast_slice(vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });

        let index_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&format!("Drawable Mesh IB: {}", model_name)),
                contents: bytemuck::cast_slice(indices),
                usage: wgpu::BufferUsages::INDEX,
            });

        let mesh = MeshBuffers {
            vertex_buffer,
            index_buffer,
            draws,
        };
        for name in names {
            self.mesh_cache.insert(name.to_lowercase(), mesh.clone());
        }
    }

    pub(crate) fn remove_cached_mesh(&mut self, key: &str) {
        self.mesh_cache.remove(key);
    }

    pub(crate) fn remove_cached_texture(&mut self, key: &str) {
        self.texture_bind_groups.remove(key);
    }

    /// Check if a mesh is already cached.
    pub fn has_mesh(&self, model_name: &str) -> bool {
        self.mesh_cache.contains_key(&model_name.to_lowercase())
    }

    #[cfg(test)]
    pub(crate) fn textured_mesh_index_count(&self, model_name: &str) -> Option<u32> {
        let mesh = self.mesh_cache.get(&model_name.to_lowercase())?;
        let mut count = 0;
        for draw in mesh.draws.iter() {
            let texture = draw.texture.as_deref()?.trim().to_lowercase();
            if !self.texture_bind_groups.contains_key(&texture) {
                return None;
            }
            count += draw.indices.end - draw.indices.start;
        }
        Some(count)
    }

    pub fn load_texture(
        &mut self,
        name: &str,
        texture_data: &[u8],
    ) -> Result<(), image::ImageError> {
        if texture_data.is_empty() {
            return Ok(());
        }

        let image = image::load_from_memory(texture_data)?;
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        self.upload_texture_pixels(
            &name.trim().to_lowercase(),
            &DecodedTexturePixels {
                rgba: rgba.into_raw(),
                width,
                height,
            },
        );
        Ok(())
    }

    fn create_solid_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        color: [u8; 4],
    ) -> wgpu::Texture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Drawable Default White Texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &color,
            wgpu::TexelCopyBufferLayout {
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
        texture
    }

    fn create_texture_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        texture: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Drawable Texture BG"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }
}
