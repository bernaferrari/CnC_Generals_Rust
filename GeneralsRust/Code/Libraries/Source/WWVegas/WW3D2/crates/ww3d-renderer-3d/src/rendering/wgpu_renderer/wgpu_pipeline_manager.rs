//! WGPU pipeline manager bridging WW3D shader/material state to wgpu::RenderPipeline
use crate::rendering::shader_system::shader::{
    AlphaTestType, DepthCompareType, DepthMaskType, DstBlendFuncType, ShaderClass,
    SrcBlendFuncType,
};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;
use ww3d_gpu::device::GpuDevice;

/// Maximum number of texture stages that the fixed-function compatibility shaders support.
///
/// The classic renderer exposed eight texture stages. The WGSL pipelines mirror that layout by
/// packing two stages per bind group (2×2D + 2×cube + samplers).
pub const MAX_TEXTURE_STAGES: usize = 8;
pub const TEXTURES_PER_GROUP: usize = 2;
pub const MAX_TEXTURE_STAGE_GROUPS: usize = MAX_TEXTURE_STAGES.div_ceil(TEXTURES_PER_GROUP);

// WGPU rebinds valid groups from the first group that changed through the end
// of the layout. Keep material textures before the per-draw dynamic offsets.
pub(crate) const MESH_TEXTURE_GROUP: u32 = 1;
pub(crate) const MESH_UV_GROUP: u32 = 2;
pub(crate) const MESH_MODEL_GROUP: u32 = 3;
pub(crate) const MESH_DIFFUSE_COLOR_BINDING: u32 = (MAX_TEXTURE_STAGES * 3) as u32;

fn mesh_binding_order(source: &str) -> String {
    // Material textures and vertex colors are stable across draws and use
    // one group. Keep them before the per-draw dynamic model bindings.
    let mut output = String::with_capacity(source.len());
    let mut parts = source.split("@group(");
    output.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let (slot, suffix) = part.split_once(')').expect("mesh shader group syntax");
        let (binding, body) = suffix
            .trim_start()
            .strip_prefix("@binding(")
            .and_then(|declaration| declaration.split_once(')'))
            .expect("mesh shader binding syntax");
        let binding: u32 = binding.parse().expect("mesh shader binding index");
        let (slot, offset) = match slot {
            "0" => (0, 0),
            "1" => (MESH_MODEL_GROUP, 0),
            "2" => (MESH_UV_GROUP, 0),
            "3" => (MESH_TEXTURE_GROUP, 0),
            "4" => (MESH_TEXTURE_GROUP, 6),
            "5" => (MESH_TEXTURE_GROUP, 12),
            "6" => (MESH_TEXTURE_GROUP, 18),
            "7" => (MESH_TEXTURE_GROUP, MESH_DIFFUSE_COLOR_BINDING),
            _ => panic!("unexpected mesh shader bind group {slot}"),
        };
        write!(output, "@group({slot}) @binding({}){body}", binding + offset)
            .expect("write to String");
    }
    output
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VertexFormat {
    Basic,   // position, normal, texture coordinates
    Skinned, // position, normal, texture coordinates, bone indices, bone weights
    Line,    // position, color
    /// C++ `W3DShroudMaterialPass` rigid geometry.  This has a dedicated
    /// shader because its texture coordinates are projected from world X/Z,
    /// not read from authored mesh UVs.
    ProjectedShroudBasic,
    /// C++ `W3DShroudMaterialPass` skinned geometry.  The vertex stage keeps
    /// the source bone palette path, then projects the resulting world X/Z.
    ProjectedShroudSkinned,
}

/// Temporary bits owned by the behind-building pass after ordinary meshes.
pub const OCCLUSION_BUILDING_BIT: u32 = 0x80;
pub const OCCLUSION_UNIT_BIT: u32 = 0x40;

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum OcclusionMaskLayer {
    Building,
    Unit,
    /// Unshifted coverage, independent of depth quantization or scene batching.
    SelectionInterior,
    /// Offset selected geometry outside the visible, unshifted silhouette.
    SelectionEdge,
}

impl OcclusionMaskLayer {
    pub const fn reference(self) -> u32 {
        match self {
            Self::Building | Self::SelectionInterior => OCCLUSION_BUILDING_BIT,
            Self::Unit | Self::SelectionEdge => OCCLUSION_BUILDING_BIT | OCCLUSION_UNIT_BIT,
        }
    }

    fn depth_stencil(self, state: &mut wgpu::DepthStencilState) {
        state.depth_write_enabled = Some(false);
        let (compare, depth, read_mask, write_mask) = match self {
            Self::Building => (wgpu::CompareFunction::Always, wgpu::CompareFunction::Equal, 0, OCCLUSION_BUILDING_BIT),
            Self::SelectionInterior => (wgpu::CompareFunction::Always, wgpu::CompareFunction::Always, 0, OCCLUSION_BUILDING_BIT),
            // The center mask owns the high bit. Reject it and nearer scenery,
            // then mark both bits for the existing full-screen color resolve.
            Self::SelectionEdge => (
                wgpu::CompareFunction::NotEqual,
                wgpu::CompareFunction::LessEqual,
                OCCLUSION_BUILDING_BIT,
                OCCLUSION_BUILDING_BIT | OCCLUSION_UNIT_BIT,
            ),
            Self::Unit => (wgpu::CompareFunction::Equal, wgpu::CompareFunction::Greater, OCCLUSION_BUILDING_BIT, OCCLUSION_UNIT_BIT),
        };
        state.depth_compare = Some(depth);
        let face = wgpu::StencilFaceState {
            compare,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Replace,
        };
        state.stencil = wgpu::StencilState { front: face, back: face, read_mask, write_mask };
    }
}

/// Canonical shader-module variant: exactly the state that selects the WGSL
/// source in `get_or_create_with_occlusion`. Two `ShaderClass` bit patterns
/// that select the same source share one variant and one compiled module.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
#[repr(u8)]
enum ShaderVariantId {
    Line,
    Skinned,
    ProjectedShroudSkinned,
    BasicOpaque,
    BasicAlpha,
    BasicAdditive,
    BasicDecal,
    ProjectedShroudBasic,
}

/// Mirror of the source-selection ladder in `get_or_create_with_occlusion`.
fn shader_variant(vertex_format: VertexFormat, shader: &ShaderClass) -> ShaderVariantId {
    match vertex_format {
        VertexFormat::Line => ShaderVariantId::Line,
        VertexFormat::Skinned => ShaderVariantId::Skinned,
        VertexFormat::ProjectedShroudSkinned => ShaderVariantId::ProjectedShroudSkinned,
        VertexFormat::ProjectedShroudBasic => ShaderVariantId::ProjectedShroudBasic,
        VertexFormat::Basic => {
            if shader.get_src_blend_func() == SrcBlendFuncType::SrcAlpha
                && shader.get_dst_blend_func() == DstBlendFuncType::InvSrcAlpha
            {
                ShaderVariantId::BasicAlpha
            } else if shader.get_src_blend_func() == SrcBlendFuncType::One
                && shader.get_dst_blend_func() == DstBlendFuncType::One
            {
                ShaderVariantId::BasicAdditive
            } else if shader.get_depth_compare() == DepthCompareType::Always
                && shader.get_depth_mask() == DepthMaskType::Disable
            {
                ShaderVariantId::BasicDecal
            } else {
                ShaderVariantId::BasicOpaque
            }
        }
    }
}

/// Canonical pipeline key: exactly the state that affects the resulting
/// `wgpu::RenderPipelineDescriptor` (and nothing else). `skinned`,
/// `has_lighting`, `has_fog`, `texture_stage_mask`, and all shader bits that
/// only feed uniforms or vertex colors (primary/secondary gradient, fog,
/// texturing, detail funcs, npatch) are intentionally absent: they never
/// change the compiled pipeline, so two materials differing only in those
/// bits now share one cache entry instead of recompiling mid-combat.
#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct PipelineKey {
    compact_skin: bool,
    shader_variant: u8,
    alpha_test: bool,
    /// Canonical decomposition of the final `wgpu::BlendState`:
    /// `(color_src, color_dst, color_op, alpha_src, alpha_dst, alpha_op)`.
    blend: (u8, u8, u8, u8, u8, u8),
    /// Final depth write/compare after the occlusion-layer mutation, so two
    /// shaders that collapse to the same depth state share one entry.
    depth_write: bool,
    depth_compare: u8,
    cull_back: bool,
    primitive_topology: u8, // 0=TriangleList, 1=LineList, 2=TriangleStrip
    vertex_format: u8,      // 0=basic, 1=skinned, 2=line, 3/4=projected shroud
    color_format: wgpu::TextureFormat,
    /// Canonical depth format: `None` resolves to `SCENE_DEPTH_FORMAT` before
    /// keying, so `None` and `Some(SCENE_DEPTH_FORMAT)` share one entry.
    depth_format: wgpu::TextureFormat,
    depth_bias: i32,
    occlusion_mask: Option<OcclusionMaskLayer>,
}

fn blend_factor_id(factor: wgpu::BlendFactor) -> u8 {
    factor as u8
}

fn canonical_blend_key(blend: &wgpu::BlendState) -> (u8, u8, u8, u8, u8, u8) {
    (
        blend_factor_id(blend.color.src_factor),
        blend_factor_id(blend.color.dst_factor),
        blend.color.operation as u8,
        blend_factor_id(blend.alpha.src_factor),
        blend_factor_id(blend.alpha.dst_factor),
        blend.alpha.operation as u8,
    )
}

fn compare_function_id(compare: wgpu::CompareFunction) -> u8 {
    compare as u8
}

#[derive(Debug)]
pub struct WgpuPipelineManager {
    gpu_device: Arc<GpuDevice>,
    cache: HashMap<PipelineKey, Arc<wgpu::RenderPipeline>>,
    /// Naga/wgpu shader modules keyed by the exact state that selects their
    /// final WGSL source: `(variant, source_unmodified)`. Parsing and
    /// validating a multi-thousand-line mesh shader is the dominant per-miss
    /// CPU cost and is invariant across materials.
    shader_modules: HashMap<(u8, bool), wgpu::ShaderModule>,
    /// Pipeline layouts keyed by vertex-format id: the bind group layouts
    /// depend only on the vertex format, never on the material.
    pipeline_layouts: HashMap<u8, wgpu::PipelineLayout>,
    /// Actual `device.create_render_pipeline` calls (cache misses only).
    compiled_count: u64,
}

impl WgpuPipelineManager {
    pub fn new(gpu_device: Arc<GpuDevice>) -> Self {
        Self {
            gpu_device,
            cache: HashMap::new(),
            shader_modules: HashMap::new(),
            pipeline_layouts: HashMap::new(),
            compiled_count: 0,
        }
    }

    /// Number of real `device.create_render_pipeline` invocations so far.
    pub fn compiled_count(&self) -> u64 {
        self.compiled_count
    }

    /// Number of live entries in the pipeline cache.
    pub fn cached_count(&self) -> usize {
        self.cache.len()
    }

    /// Pre-compile the canonical combat pipeline set so no material variant
    /// first visible mid-combat pays a synchronous driver compile. Shader
    /// modules and pipeline layouts are shared across all of these, so the
    /// cost is one upfront batch of driver pipeline compilations at init.
    ///
    /// Returns the number of cache entries present after the call.
    pub fn prewarm_combat_pipelines(
        &mut self,
        color_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
    ) -> usize {
        use crate::rendering::shader_system::shader::{
            AlphaTestType, CullModeType, DepthCompareType, DepthMaskType, DstBlendFuncType,
            SrcBlendFuncType,
        };
        let shader = |src: SrcBlendFuncType,
                      dst: DstBlendFuncType,
                      depth_mask: DepthMaskType,
                      depth_compare: DepthCompareType,
                      cull: CullModeType,
                      alpha_test: AlphaTestType| {
            let mut shader = ShaderClass::preset_opaque_solid();
            shader.set_src_blend_func(src);
            shader.set_dst_blend_func(dst);
            shader.set_depth_mask(depth_mask);
            shader.set_depth_compare(depth_compare);
            shader.set_cull_mode(cull);
            shader.set_alpha_test(alpha_test);
            shader
        };
        let layers = [
            None,
            Some(OcclusionMaskLayer::Building),
            Some(OcclusionMaskLayer::Unit),
            Some(OcclusionMaskLayer::SelectionInterior),
            Some(OcclusionMaskLayer::SelectionEdge),
        ];
        let culls = [CullModeType::Enable, CullModeType::Disable];
        let atests = [AlphaTestType::Disable, AlphaTestType::Enable];
        let tri = wgpu::PrimitiveTopology::TriangleList;

        // Opaque (Basic + Skinned): the workhorse combat variants, including
        // every occlusion-mask redraw layer.
        for vertex_format in [VertexFormat::Basic, VertexFormat::Skinned] {
            let skinned = matches!(vertex_format, VertexFormat::Skinned);
            for cull in culls {
                for atest in atests {
                    let opaque = shader(
                        SrcBlendFuncType::One,
                        DstBlendFuncType::Zero,
                        DepthMaskType::Enable,
                        DepthCompareType::Lequal,
                        cull,
                        atest,
                    );
                    for layer in layers {
                        self.get_or_create_with_occlusion(
                            &opaque, false, skinned, true, true, tri, vertex_format,
                            color_format, depth_format, 0, false, layer,
                        );
                    }
                    // The first infantry formation can arrive mid-match.
                    // Compile its common solid and cutout draws at load time.
                    if skinned {
                        self.get_or_create_with_occlusion(
                            &opaque, true, true, true, true, tri, vertex_format,
                            color_format, depth_format, 0, false, None,
                        );
                    }
                    // Alpha blend: fading corpses, smoke, transparent props.
                    for depth_mask in [DepthMaskType::Disable, DepthMaskType::Enable] {
                        let alpha = shader(
                            SrcBlendFuncType::SrcAlpha,
                            DstBlendFuncType::InvSrcAlpha,
                            depth_mask,
                            DepthCompareType::Lequal,
                            cull,
                            atest,
                        );
                        self.get_or_create(
                            &alpha, 0, skinned, true, true, tri, vertex_format,
                            color_format, depth_format, 0, false,
                        );
                    }
                }
                // Additive: explosions, muzzle flashes, lasers (never alpha
                // tested in practice; depth writes stay off).
                for (src, dst) in [
                    (SrcBlendFuncType::One, DstBlendFuncType::One),
                    (SrcBlendFuncType::SrcAlpha, DstBlendFuncType::One),
                ] {
                    let additive = shader(
                        src,
                        dst,
                        DepthMaskType::Disable,
                        DepthCompareType::Lequal,
                        cull,
                        AlphaTestType::Disable,
                    );
                    self.get_or_create(
                        &additive, 0, skinned, true, true, tri, vertex_format,
                        color_format, depth_format, 0, false,
                    );
                }
                // Decal: depth compare Always, no depth writes, both blend
                // flavors and both alpha-test states (scorch marks, cleanup
                // decals).
                for (src, dst) in [
                    (SrcBlendFuncType::SrcAlpha, DstBlendFuncType::InvSrcAlpha),
                    (SrcBlendFuncType::One, DstBlendFuncType::Zero),
                ] {
                    for atest in atests {
                        let decal = shader(
                            src,
                            dst,
                            DepthMaskType::Disable,
                            DepthCompareType::Always,
                            cull,
                            atest,
                        );
                        self.get_or_create(
                            &decal, 0, skinned, true, true, tri, vertex_format,
                            color_format, depth_format, 0, false,
                        );
                    }
                }
            }
        }

        // Projected shroud (rigid + skinned), both cull modes.
        let shroud =
            crate::rendering::projected_shroud::ProjectedShroudMaterialPassContract::CXX.shader();
        for (vertex_format, skinned) in [
            (VertexFormat::ProjectedShroudBasic, false),
            (VertexFormat::ProjectedShroudSkinned, true),
        ] {
            for two_sided in [false, true] {
                self.get_or_create(
                    &shroud, 0, skinned, true, true, tri, vertex_format,
                    color_format, depth_format, 0, two_sided,
                );
            }
        }

        // Lines: opaque + alpha presets, depth writes on and off.
        for (src, dst) in [
            (SrcBlendFuncType::One, DstBlendFuncType::Zero),
            (SrcBlendFuncType::SrcAlpha, DstBlendFuncType::InvSrcAlpha),
        ] {
            for depth_mask in [DepthMaskType::Enable, DepthMaskType::Disable] {
                let line = shader(
                    src,
                    dst,
                    depth_mask,
                    DepthCompareType::Lequal,
                    CullModeType::Disable,
                    AlphaTestType::Disable,
                );
                self.get_or_create(
                    &line, 0, false, false, false, wgpu::PrimitiveTopology::LineList,
                    VertexFormat::Line, color_format, depth_format, 0, false,
                );
            }
        }
        self.cache.len()
    }

    pub fn get_or_create(
        &mut self,
        shader: &ShaderClass,
        _texture_stage_mask: u8,
        skinned: bool,
        has_lighting: bool,
        has_fog: bool,
        primitive_topology: wgpu::PrimitiveTopology,
        vertex_format: VertexFormat,
        color_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        depth_bias: i32,
        force_two_sided: bool,
    ) -> Arc<wgpu::RenderPipeline> {
        self.get_or_create_with_occlusion(
            shader, false, skinned, has_lighting, has_fog, primitive_topology,
            vertex_format, color_format, depth_format, depth_bias, force_two_sided, None,
        )
    }

    pub(crate) fn get_or_create_with_occlusion(
        &mut self,
        shader: &ShaderClass,
        compact_skin: bool,
        skinned: bool,
        has_lighting: bool,
        has_fog: bool,
        primitive_topology: wgpu::PrimitiveTopology,
        vertex_format: VertexFormat,
        color_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        depth_bias: i32,
        force_two_sided: bool,
        occlusion_mask: Option<OcclusionMaskLayer>,
    ) -> Arc<wgpu::RenderPipeline> {
        let topology_id = match primitive_topology {
            wgpu::PrimitiveTopology::TriangleList => 0,
            wgpu::PrimitiveTopology::LineList => 1,
            wgpu::PrimitiveTopology::TriangleStrip => 2,
            _ => 0,
        };

        let vertex_format_id = match vertex_format {
            VertexFormat::Basic => 0,
            VertexFormat::Skinned => 1,
            VertexFormat::Line => 2,
            VertexFormat::ProjectedShroudBasic => 3,
            VertexFormat::ProjectedShroudSkinned => 4,
        };

        let mut key = canonical_pipeline_key(
            shader,
            primitive_topology,
            vertex_format,
            color_format,
            depth_format,
            depth_bias,
            force_two_sided,
            occlusion_mask,
        );
        debug_assert!(!compact_skin || matches!(vertex_format, VertexFormat::Skinned));
        key.compact_skin = compact_skin;
        if let Some(p) = self.cache.get(&key) {
            return p.clone();
        }
        let variant = shader_variant(vertex_format, shader);
        let alpha_test = shader.get_alpha_test() == AlphaTestType::Enable;
        let blend = create_blend_state_from_shader(shader);
        let bias_state = if depth_bias != 0 {
            wgpu::DepthBiasState {
                constant: depth_bias,
                slope_scale: 0.0,
                clamp: 0.0,
            }
        } else {
            wgpu::DepthBiasState::default()
        };
        let depth_format = depth_format.unwrap_or(ww3d_gpu::SCENE_DEPTH_FORMAT);
        let mut depth_stencil =
            create_depth_stencil_state_from_shader(shader, depth_format, bias_state);
        if let Some(layer) = occlusion_mask {
            layer.depth_stencil(&mut depth_stencil);
        }

        // Load WGSL based on shader flags and vertex format
        let device = self.gpu_device.wgpu_device();

        let shader_source: std::borrow::Cow<'static, str> = match vertex_format {
            VertexFormat::Line => include_str!("../shader_system/line.wgsl").into(),
            VertexFormat::Skinned => crate::rendering::shader_system::SKINNED_MESH_SOURCE.into(),
            VertexFormat::ProjectedShroudSkinned => {
                concat!(
                    include_str!("../shader_system/projected_shroud_skinned.wgsl"),
                    include_str!("../shader_system/projected_shroud_fragment.wgsl"),
                )
                .into()
            }
            VertexFormat::Basic => {
                if shader.get_src_blend_func() == SrcBlendFuncType::SrcAlpha
                    && shader.get_dst_blend_func() == DstBlendFuncType::InvSrcAlpha
                {
                    crate::rendering::shader_system::ALPHA_MESH_SOURCE.into()
                } else if shader.get_src_blend_func() == SrcBlendFuncType::One
                    && shader.get_dst_blend_func() == DstBlendFuncType::One
                {
                    include_str!("../shader_system/additive.wgsl").into()
                } else if shader.get_depth_compare() == DepthCompareType::Always
                    && shader.get_depth_mask() == DepthMaskType::Disable
                {
                    include_str!("../shader_system/decal.wgsl").into()
                } else {
                    crate::rendering::shader_system::OPAQUE_MESH_SOURCE.into()
                }
            }
            VertexFormat::ProjectedShroudBasic => {
                concat!(
                    include_str!("../shader_system/projected_shroud_basic.wgsl"),
                    include_str!("../shader_system/projected_shroud_fragment.wgsl"),
                )
                .into()
            }
        };
        // C++ parity: W3D applies the alpha test only when the ShaderClass
        // ALPHATEST bit is authored — ShaderClass::Apply drives
        // D3DRS_ALPHATESTENABLE from BOOL(Get_Alpha_Test()) (shader.cpp:998)
        // with a 0x60 reference (shader.cpp:427), and the default device state
        // is ALPHATESTENABLE=FALSE with ALPHAREF=0 (dx8wrapper.cpp:3682/3688).
        // Gate the alpha.wgsl/decal.wgsl discard on that authored bit:
        // materials without it compile with a 0.0 threshold, which
        // `final_alpha < alpha_threshold` can never fire on (default
        // no-discard); materials with the bit keep the 96/255 reference.
        let material_mesh = matches!(vertex_format, VertexFormat::Basic | VertexFormat::Skinned);
        // The alpha-test gate only rewrites sources containing the discard
        // threshold; key the module cache on whether the source survives
        // unmodified so both alpha-test states share one module elsewhere.
        let source_has_threshold = shader_source.contains("96.0 / 255.0");
        let source_unmodified = alpha_test || !source_has_threshold;
        let module_key = (variant as u8, source_unmodified);
        let module = if let Some(module) = self.shader_modules.get(&module_key) {
            module
        } else {
            let shader_source = gate_alpha_test_discard(&shader, shader_source);
            let shader_source = if material_mesh {
                std::borrow::Cow::Owned(mesh_binding_order(&shader_source))
            } else {
                shader_source
            };
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("WW3D Shader Module"),
                source: wgpu::ShaderSource::Wgsl(shader_source.into()),
            });
            self.shader_modules.entry(module_key).or_insert(module)
        };

        let pipeline_layout = if let Some(layout) = self.pipeline_layouts.get(&vertex_format_id)
        {
            layout
        } else {
            let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Camera BGL"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: !matches!(vertex_format, VertexFormat::Line),
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
            let model_bgl = if matches!(vertex_format, VertexFormat::Line) {
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Model BGL"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                })
            } else {
                // Live forward pass: model + lighting + cascade shadow map (PCF).
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Model+CSM BGL"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: true,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: true,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                multisampled: false,
                                view_dimension: wgpu::TextureViewDimension::D2Array,
                                sample_type: wgpu::TextureSampleType::Depth,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 4,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                            count: None,
                        },
                    ],
                })
            };
            let uv_bgl = match vertex_format {
                VertexFormat::Line => None,
                VertexFormat::Skinned | VertexFormat::ProjectedShroudSkinned => Some(
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("Skinned UV and Bones BGL"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::VERTEX,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Uniform,
                                    has_dynamic_offset: true,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                        ],
                    }),
                ),
                VertexFormat::Basic | VertexFormat::ProjectedShroudBasic => Some(
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("UV Transform BGL"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Uniform,
                                    has_dynamic_offset: true,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::VERTEX,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                        ],
                    }),
                ),
            };
            let texture_stages = match vertex_format {
                VertexFormat::Line => 0,
                VertexFormat::ProjectedShroudBasic | VertexFormat::ProjectedShroudSkinned => {
                    TEXTURES_PER_GROUP
                }
                VertexFormat::Basic | VertexFormat::Skinned => MAX_TEXTURE_STAGES,
            };
            let texture_bgl = (texture_stages != 0).then(|| {
                let mut entries = Vec::with_capacity(texture_stages * 3 + 2);
                for i in 0..texture_stages {
                    let binding_base = (i * 3) as u32;
                    entries.push(wgpu::BindGroupLayoutEntry {
                        binding: binding_base,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float {
                                filterable: true,
                            },
                        },
                        count: None,
                    });
                    entries.push(wgpu::BindGroupLayoutEntry {
                        binding: binding_base + 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::Cube,
                            sample_type: wgpu::TextureSampleType::Float {
                                filterable: true,
                            },
                        },
                        count: None,
                    });
                    entries.push(wgpu::BindGroupLayoutEntry {
                        binding: binding_base + 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    });
                }
                if material_mesh {
                    for binding in MESH_DIFFUSE_COLOR_BINDING..=MESH_DIFFUSE_COLOR_BINDING + 1 {
                        entries.push(wgpu::BindGroupLayoutEntry {
                            binding,
                            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        });
                    }
                }
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("WW3D Texture and Vertex Color BGL"),
                    entries: &entries,
                })
            });

            let mut bgls = vec![&camera_bgl];
            if material_mesh {
                bgls.extend(texture_bgl.iter());
                bgls.extend(uv_bgl.iter());
                bgls.push(&model_bgl);
            } else {
                // Lines and projected shroud retain their authored shader slots.
                bgls.push(&model_bgl);
                bgls.extend(uv_bgl.iter());
                bgls.extend(texture_bgl.iter());
            }

            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("WW3D Pipeline Layout"),
                bind_group_layouts: &bgls.iter().copied().map(Some).collect::<Vec<_>>(),
                immediate_size: 0,
            });

            self.pipeline_layouts
                .entry(vertex_format_id)
                .or_insert(pipeline_layout)
        };

        // Vertex formats based on vertex format type
        let vertex_layout = match vertex_format {
            VertexFormat::Line => {
                wgpu::VertexBufferLayout {
                    array_stride: (std::mem::size_of::<[f32; 3]>()
                        + std::mem::size_of::<[f32; 4]>()) as u64, // pos + color
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 12,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                }
            }
            VertexFormat::Skinned | VertexFormat::ProjectedShroudSkinned => {
                // MeshRenderManager packs four UV sets, followed by the four
                // bone indices and four weights.  Texture *stages* may be
                // eight, but the vertex ABI is four UV attributes (the same
                // ABI used by shader.rs and the WGSL inputs).
                let stride_bytes = (3 + 3 + (4 * 2) + 4 + 4) * std::mem::size_of::<f32>();
                wgpu::VertexBufferLayout {
                    array_stride: stride_bytes as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 12,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 24,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 32,
                            shader_location: 3,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 40,
                            shader_location: 4,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 48,
                            shader_location: 5,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 56,
                            shader_location: 6,
                            format: wgpu::VertexFormat::Uint32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 72,
                            shader_location: 7,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                }
            }
            VertexFormat::Basic | VertexFormat::ProjectedShroudBasic => {
                let stride_bytes = (3 + 3 + (4 * 2)) * std::mem::size_of::<f32>();
                wgpu::VertexBufferLayout {
                    array_stride: stride_bytes as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 12,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 24,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 32,
                            shader_location: 3,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 40,
                            shader_location: 4,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 48,
                            shader_location: 5,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                    ],
                }
            }
        };

        self.compiled_count += 1;
        log::debug!(
            "mesh pipeline cache miss #{}: variant={} alpha_test={} cull_back={} vf={} occlusion={:?}",
            self.compiled_count,
            key.shader_variant,
            key.alpha_test,
            key.cull_back,
            key.vertex_format,
            key.occlusion_mask,
        );
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("WW3D Render Pipeline"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(if compact_skin { "vs_compact" } else { "vs_main" }),
                buffers: &[Some(vertex_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(if compact_skin { "fs_compact" } else { "fs_main" }),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(blend),
                    write_mask: if occlusion_mask.is_some() {
                        wgpu::ColorWrites::empty()
                    } else {
                        wgpu::ColorWrites::ALL
                    },
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: primitive_topology,
                strip_index_format: if matches!(
                    primitive_topology,
                    wgpu::PrimitiveTopology::TriangleStrip
                ) {
                    Some(wgpu::IndexFormat::Uint16)
                } else {
                    None
                },
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: if force_two_sided
                    || shader.get_cull_mode()
                        != crate::rendering::shader_system::shader::CullModeType::Enable
                {
                    None
                } else {
                    Some(wgpu::Face::Back)
                },
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(depth_stencil),
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });

        let arc = Arc::new(pipeline);
        self.cache.insert(key, arc.clone());
        arc
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::projected_shroud::ProjectedShroudMaterialPassContract;
    use std::sync::Arc;
    use std::sync::mpsc;
    use wgpu::util::DeviceExt;

    use crate::rendering::shader_system::shader::{
        AlphaTestType, CullModeType, DepthCompareType, DepthMaskType, DstBlendFuncType,
        FogFuncType, PriGradientType, SrcBlendFuncType, TexturingType,
    };

    fn key_of(
        shader: &ShaderClass,
        vertex_format: VertexFormat,
        depth_format: Option<wgpu::TextureFormat>,
        depth_bias: i32,
        force_two_sided: bool,
        occlusion_mask: Option<OcclusionMaskLayer>,
    ) -> PipelineKey {
        canonical_pipeline_key(
            shader,
            wgpu::PrimitiveTopology::TriangleList,
            vertex_format,
            wgpu::TextureFormat::Bgra8Unorm,
            depth_format,
            depth_bias,
            force_two_sided,
            occlusion_mask,
        )
    }

    #[test]
    fn pipeline_key_canonicalization_ignores_non_pipeline_state() {
        let base = ShaderClass::preset_opaque_solid();
        let reference = key_of(&base, VertexFormat::Basic, None, 0, false, None);

        // Uniform-only shader bits: primary gradient, fog, texturing all feed
        // material uniforms or vertex colors, never the pipeline descriptor.
        for mutate in [
            (|s: &mut ShaderClass| s.set_pri_gradient(PriGradientType::Add))
                as fn(&mut ShaderClass),
            |s: &mut ShaderClass| s.set_fog_func(FogFuncType::Enable),
            |s: &mut ShaderClass| s.set_texturing(TexturingType::Enable),
        ] {
            let mut variant = base;
            mutate(&mut variant);
            assert_ne!(
                variant.get_bits(),
                base.get_bits(),
                "test mutation must actually change shader bits"
            );
            assert_eq!(
                key_of(&variant, VertexFormat::Basic, None, 0, false, None),
                reference,
                "non-pipeline shader bits must not change the key"
            );
        }

        // `skinned`/`has_lighting`/`has_fog` are not even inputs of the key:
        // they never influenced the descriptor, only the old cache key.
        // Depth format None resolves to SCENE_DEPTH_FORMAT before keying.
        assert_eq!(
            key_of(&base, VertexFormat::Basic, Some(ww3d_gpu::SCENE_DEPTH_FORMAT), 0, false, None),
            reference,
            "None and Some(SCENE_DEPTH_FORMAT) must share one key"
        );
    }

    #[test]
    fn pipeline_key_canonicalization_distinguishes_pipeline_state() {
        let base = ShaderClass::preset_opaque_solid();
        let reference = key_of(&base, VertexFormat::Basic, None, 0, false, None);
        let distinct = |mutate: fn(&mut ShaderClass)| {
            let mut variant = base;
            mutate(&mut variant);
            key_of(&variant, VertexFormat::Basic, None, 0, false, None)
        };
        assert_ne!(
            distinct(|s| s.set_alpha_test(AlphaTestType::Enable)),
            reference,
            "alpha test"
        );
        assert_ne!(
            distinct(|s| {
                s.set_src_blend_func(SrcBlendFuncType::SrcAlpha);
                s.set_dst_blend_func(DstBlendFuncType::InvSrcAlpha);
            }),
            reference,
            "blend funcs"
        );
        assert_ne!(
            distinct(|s| s.set_depth_mask(DepthMaskType::Disable)),
            reference,
            "depth mask"
        );
        assert_ne!(
            distinct(|s| s.set_depth_compare(DepthCompareType::Less)),
            reference,
            "depth compare"
        );
        assert_ne!(
            distinct(|s| s.set_cull_mode(CullModeType::Disable)),
            reference,
            "cull mode"
        );
        assert_ne!(
            key_of(&base, VertexFormat::Basic, None, 0, true, None),
            reference,
            "force two sided"
        );
        assert_ne!(
            key_of(&base, VertexFormat::Basic, None, 2, false, None),
            reference,
            "depth bias"
        );
        for layer in [
            OcclusionMaskLayer::Building,
            OcclusionMaskLayer::Unit,
            OcclusionMaskLayer::SelectionInterior,
            OcclusionMaskLayer::SelectionEdge,
        ] {
            assert_ne!(
                key_of(&base, VertexFormat::Basic, None, 0, false, Some(layer)),
                reference,
                "occlusion layer {layer:?}"
            );
        }
        // Line pipelines ignore the variant ladder, so blend state alone
        // must distinguish keys there.
        let line_alpha = {
            let mut s = base;
            s.set_src_blend_func(SrcBlendFuncType::SrcAlpha);
            s.set_dst_blend_func(DstBlendFuncType::InvSrcAlpha);
            s
        };
        assert_ne!(
            key_of(&line_alpha, VertexFormat::Line, None, 0, false, None),
            key_of(&base, VertexFormat::Line, None, 0, false, None),
            "blend distinguishes line pipeline keys"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn unused_bit_variants_compile_one_pipeline_and_prewarm_covers_combat_presets() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("native pipeline prewarm GPU adapter");
        // STANDALONE DEVICE: #[cfg(test)] pipeline cache test, not on the game path.
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_bind_groups: 4,
                max_sampled_textures_per_shader_stage: 17,
                ..Default::default()
            },
            label: Some("pipeline-prewarm-test"),
            ..Default::default()
        }))
        .expect("native pipeline prewarm GPU device");
        let gpu = Arc::new(GpuDevice::from_shared(Arc::new(device), Arc::new(queue)));
        let mut manager = WgpuPipelineManager::new(gpu);
        let color = wgpu::TextureFormat::Bgra8Unorm;
        // Occlusion-mask pipelines use the stencil aspect, so match the
        // production scene depth format exactly.
        let depth = Some(ww3d_gpu::SCENE_DEPTH_FORMAT);
        let tri = wgpu::PrimitiveTopology::TriangleList;

        // (a) Materials differing only in non-pipeline bits compile once.
        let base = ShaderClass::preset_opaque_solid();
        manager.get_or_create(&base, 0, false, true, true, tri, VertexFormat::Basic, color, depth, 0, false);
        assert_eq!(manager.compiled_count(), 1);
        for mutate in [
            (|s: &mut ShaderClass| s.set_pri_gradient(PriGradientType::Add))
                as fn(&mut ShaderClass),
            |s: &mut ShaderClass| s.set_fog_func(FogFuncType::Enable),
            |s: &mut ShaderClass| s.set_texturing(TexturingType::Enable),
        ] {
            let mut variant = base;
            mutate(&mut variant);
            manager.get_or_create(&variant, 0, false, true, true, tri, VertexFormat::Basic, color, depth, 0, false);
        }
        // has_lighting/has_fog/skinned flag variations must also hit the cache.
        manager.get_or_create(&base, 0, false, false, false, tri, VertexFormat::Basic, color, depth, 0, false);
        manager.get_or_create(&base, 3, true, false, true, tri, VertexFormat::Basic, color, depth, 0, false);
        assert_eq!(
            manager.compiled_count(),
            1,
            "materials differing only in unused bits must share one compiled pipeline"
        );

        // (b) After prewarm, standard combat presets compile nothing new.
        manager.prewarm_combat_pipelines(color, depth);
        let compiled_after_prewarm = manager.compiled_count();
        assert!(
            compiled_after_prewarm >= 20,
            "prewarm should compile the combat set, got {compiled_after_prewarm}"
        );
        manager.get_or_create_with_occlusion(
            &base, true, true, true, true, tri, VertexFormat::Skinned,
            color, depth, 0, false, None,
        );
        let mut requests = Vec::new();
        for skinned in [false, true] {
            let vertex_format = if skinned { VertexFormat::Skinned } else { VertexFormat::Basic };
            requests.push((ShaderClass::preset_opaque_solid(), vertex_format, skinned));
            requests.push((ShaderClass::preset_alpha_solid(), vertex_format, skinned));
            // Alpha-test foliage/chainlink style: opaque + alpha test.
            let mut atest = ShaderClass::preset_opaque_solid();
            atest.set_alpha_test(AlphaTestType::Enable);
            requests.push((atest, vertex_format, skinned));
            // Additive explosion / muzzle flash.
            let mut additive = ShaderClass::preset_opaque_solid();
            additive.set_src_blend_func(SrcBlendFuncType::One);
            additive.set_dst_blend_func(DstBlendFuncType::One);
            additive.set_depth_mask(DepthMaskType::Disable);
            requests.push((additive, vertex_format, skinned));
        }
        for (shader, vertex_format, skinned) in &requests {
            manager.get_or_create(shader, 0, *skinned, true, true, tri, *vertex_format, color, depth, 0, false);
        }
        // Occlusion-mask redraws of opaque skinned/rigid meshes.
        let occluded = ShaderClass::preset_opaque_solid();
        for layer in [
            OcclusionMaskLayer::Building,
            OcclusionMaskLayer::Unit,
            OcclusionMaskLayer::SelectionInterior,
            OcclusionMaskLayer::SelectionEdge,
        ] {
            manager.get_or_create_with_occlusion(
                &occluded, false, false, true, true, tri, VertexFormat::Basic, color, depth, 0,
                false, Some(layer),
            );
        }
        // Projected shroud, both formats.
        let shroud = ProjectedShroudMaterialPassContract::CXX.shader();
        manager.get_or_create(&shroud, 0, false, true, true, tri, VertexFormat::ProjectedShroudBasic, color, depth, 0, false);
        manager.get_or_create(&shroud, 0, true, true, true, tri, VertexFormat::ProjectedShroudSkinned, color, depth, 0, false);
        assert_eq!(
            manager.compiled_count(),
            compiled_after_prewarm,
            "no combat preset may compile a pipeline after prewarm (compiled {} -> {})",
            compiled_after_prewarm,
            manager.compiled_count()
        );
    }

    /// Exercise the real WGPU shader/pipeline validator when a software or
    /// hardware adapter is available.  Headless CI is allowed to skip this
    /// test, but environments that can render must validate both projected
    /// shader modules and their bind-group/vertex ABI rather than only
    /// compiling the Rust source that includes them.
    #[test]
    fn projected_shroud_pipelines_validate_on_available_adapter() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::all(), ..wgpu::InstanceDescriptor::new_without_display_handle() });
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
        // STANDALONE DEVICE: #[cfg(test)] pipeline ABI test, not on the game path.
        let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                label: Some("projected-shroud-pipeline-test"),
                ..Default::default()
            }))
        else {
            return;
        };
        let gpu = Arc::new(GpuDevice::from_shared(Arc::new(device), Arc::new(queue)));
        let mut manager = WgpuPipelineManager::new(gpu);
        let shader = ProjectedShroudMaterialPassContract::CXX.shader();
        let _rigid = manager.get_or_create(
            &shader,
            0,
            false,
            false,
            false,
            wgpu::PrimitiveTopology::TriangleList,
            VertexFormat::ProjectedShroudBasic,
            wgpu::TextureFormat::Bgra8Unorm,
            Some(wgpu::TextureFormat::Depth32Float),
            0,
            false,
        );
        let _skinned = manager.get_or_create(
            &shader,
            0,
            true,
            false,
            false,
            wgpu::PrimitiveTopology::TriangleList,
            VertexFormat::ProjectedShroudSkinned,
            wgpu::TextureFormat::Bgra8Unorm,
            Some(wgpu::TextureFormat::Depth32Float),
            0,
            false,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn projected_shroud_headless_target_is_multiplied_by_frozen_level() {
        let rigid = read_projected_shroud_pixels(false, [255; 3]);
        let skinned = read_projected_shroud_pixels(true, [255; 3]);
        let dark = [102, 51, 26, 255];
        let midpoint = [153, 77, 38, 255];
        let clear = [204, 102, 51, 255];
        eprintln!("default-white shroud {rigid:?}");
        assert_eq!(rigid, skinned);
        assert_projected_shroud_pixels(rigid, [dark, dark, midpoint, clear, clear]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn projected_shroud_rigid_filters_authored_tint_before_sampling() {
        check_tinted_projected_shroud(false);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn projected_shroud_skinned_filters_authored_tint_before_sampling() {
        check_tinted_projected_shroud(true);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn check_tinted_projected_shroud(skinned: bool) {
        let pixels = read_projected_shroud_pixels(skinned, [64, 128, 192]);
        // C++ W3DShroud writes the authored RGB factor into each fogged texel and
        // stores white for a clear texel. Compare against decoded RGB565
        // at both texel centers, the midpoint, and the clamped edges.
        let dark = [26, 26, 20, 255];
        let midpoint = [115, 64, 35, 255];
        let clear = [204, 102, 51, 255];
        eprintln!("authored-tint shroud (skinned={skinned}) {pixels:?}");
        assert_projected_shroud_pixels(pixels, [dark, dark, midpoint, clear, clear]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn assert_projected_shroud_pixels(actual: [[u8; 4]; 5], expected: [[u8; 4]; 5]) {
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!(
                actual.into_iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                "projected pass color {actual:?}, expected {expected:?}"
            );
        }
    }

    // Object material bindings above the projected pass prefix remain active,
    // just as in the real mesh-to-projected-shroud transition.
    #[cfg(not(target_arch = "wasm32"))]
    fn read_projected_shroud_pixels(skinned: bool, tint: [u8; 3]) -> [[u8; 4]; 5] {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::all(), ..wgpu::InstanceDescriptor::new_without_display_handle() });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("native shroud regression GPU adapter");
        // STANDALONE DEVICE: #[cfg(test)] headless shroud test, not on the game path.
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_bind_groups: 4,
                max_sampled_textures_per_shader_stage: 17,
                ..Default::default()
            },
            label: Some("projected-shroud-headless-test"),
            ..Default::default()
        }))
        .expect("native shroud regression GPU device");

        let device = Arc::new(device);
        let queue = Arc::new(queue);
        let gpu = Arc::new(GpuDevice::from_shared(device.clone(), queue.clone()));
        let mut manager = WgpuPipelineManager::new(gpu);
        let shader = ProjectedShroudMaterialPassContract::CXX.shader();
        let vertex_format = if skinned {
            VertexFormat::ProjectedShroudSkinned
        } else {
            VertexFormat::ProjectedShroudBasic
        };
        let pipeline = manager.get_or_create(
            &shader,
            0,
            skinned,
            false,
            false,
            wgpu::PrimitiveTopology::TriangleList,
            vertex_format,
            wgpu::TextureFormat::Rgba8Unorm,
            Some(wgpu::TextureFormat::Depth32Float),
            0,
            true,
        );
        let material_pipeline = manager.get_or_create(
            &ShaderClass::default(),
            0,
            false,
            false,
            false,
            wgpu::PrimitiveTopology::TriangleList,
            VertexFormat::Basic,
            wgpu::TextureFormat::Rgba8Unorm,
            Some(wgpu::TextureFormat::Depth32Float),
            0,
            true,
        );
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("projected-shroud-color"),
            size: wgpu::Extent3d {
                width: 5,
                height: 1,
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
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("projected-shroud-depth"),
            size: wgpu::Extent3d {
                width: 5,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());

        let shroud = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("projected-shroud-r8"),
            size: wgpu::Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &shroud,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[128, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(2),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let shroud_view = shroud.create_view(&wgpu::TextureViewDescriptor::default());
        let cube = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("projected-shroud-cube-fallback"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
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
                texture: &cube,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255; 24],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
        );
        let cube_view = cube.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let mut camera = [0u32; 52];
        for base in [0usize, 16, 32] {
            camera[base] = 1.0f32.to_bits();
            camera[base + 5] = 1.0f32.to_bits();
            camera[base + 10] = 1.0f32.to_bits();
            camera[base + 15] = 1.0f32.to_bits();
        }
        camera[48..52].copy_from_slice(&[0.0f32, 0.0, 0.0, 1.0].map(f32::to_bits));
        let mut model = [0u32; 60];
        for base in [0usize, 16] {
            model[base] = 1.0f32.to_bits();
            model[base + 5] = 1.0f32.to_bits();
            model[base + 10] = 1.0f32.to_bits();
            model[base + 15] = 1.0f32.to_bits();
        }
        // Across five pixels, U is [0, 0.25, 0.5, 0.75, 1].
        model[40..44].copy_from_slice(&[0.625f32, 0.0, 0.5, 0.5].map(f32::to_bits));
        model[52..55].copy_from_slice(&tint.map(|channel| (f32::from(channel) / 255.0).to_bits()));
        model[55] = 1.0f32.to_bits();
        model[56..60].copy_from_slice(&[1.0f32, 1.0, 1.0, 0.0].map(f32::to_bits));
        let uv = [0u32; 16];

        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("projected-shroud-camera"),
            contents: bytemuck::cast_slice(&camera),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let model_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("projected-shroud-model"),
            contents: bytemuck::cast_slice(&model),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let lighting_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("projected-shroud-lighting"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        let csm_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("projected-shroud-csm"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        let uv_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("projected-shroud-uv"),
            contents: bytemuck::cast_slice(&uv),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let csm_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("projected-shroud-csm-depth"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let csm_view = csm_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let csm_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("projected-shroud-camera-group"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let model_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("projected-shroud-model-group"),
            layout: &pipeline.get_bind_group_layout(1),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: model_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: lighting_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: csm_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&csm_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&csm_sampler),
                },
            ],
        });
        let bones = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("projected-shroud-identity-bone"),
            contents: bytemuck::cast_slice(&model[..16]),
            usage: wgpu::BufferUsages::STORAGE,
        });
        // The rigid UV Transform layout carries the instance storage buffer
        // at binding 1 (Batch B): opaque.wgsl only fetches it when
        // mapper_meta.w == 2, but validation requires the binding.
        let rigid_instances = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("projected-shroud-rigid-instances"),
            contents: bytemuck::cast_slice(&model[..32]),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let uv_only = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uv_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: rigid_instances.as_entire_binding(),
            },
        ];
        let uv_and_bones = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: bones.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: uv_buffer.as_entire_binding(),
            },
        ];
        let uv_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("projected-shroud-uv-group"),
            layout: &pipeline.get_bind_group_layout(2),
            entries: if skinned { &uv_and_bones } else { &uv_only },
        });
        let texture_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("projected-shroud-texture-group"),
            layout: &pipeline.get_bind_group_layout(3),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&shroud_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&cube_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&shroud_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&cube_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let mut vertices = Vec::with_capacity(3 * if skinned { 22 } else { 14 });
        for position in [[-1.0f32, -1.0, 0.5], [3.0, -1.0, 0.5], [-1.0, 3.0, 0.5]] {
            vertices.extend_from_slice(&position);
            vertices.extend_from_slice(&[0.0, 0.0, 1.0]);
            vertices.extend_from_slice(&[0.0; 8]);
            if skinned {
                vertices.extend_from_slice(&[0.0; 4]); // bone index 0 in each lane
                vertices.extend_from_slice(&[1.0, 0.0, 0.0, 0.0]);
            }
        }
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("projected-shroud-triangle"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("projected-shroud-headless-encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("projected-shroud-headless-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.8,
                            g: 0.4,
                            b: 0.2,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.5),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            // W3DScene switches from the material layout to the projected
            // layout in the same pass. The model binding changes slots.
            pass.set_pipeline(&material_pipeline);
            pass.set_bind_group(MESH_MODEL_GROUP, &model_group, &[0, 0]);
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &camera_group, &[0]);
            pass.set_bind_group(1, &model_group, &[0, 0]);
            pass.set_bind_group(2, &uv_group, &[0]);
            pass.set_bind_group(3, &texture_group, &[]);
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            pass.draw(0..3, 0..1);
        }

        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("projected-shroud-readback"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 5,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));
        let slice = readback.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        receiver
            .recv()
            .expect("readback callback")
            .expect("readback map");
        let bytes = slice.get_mapped_range().expect("buffer map");
        let pixels = std::array::from_fn(|index| {
            bytes[index * 4..(index + 1) * 4].try_into().unwrap()
        });
        drop(bytes);
        readback.unmap();
        pixels
    }
}

/// Compute the canonical pipeline key for one draw configuration: exactly the
/// inputs that change the resulting `wgpu::RenderPipelineDescriptor`. Pure
/// and GPU-free so unit tests can verify canonicalization directly.
#[allow(clippy::too_many_arguments)]
fn canonical_pipeline_key(
    shader: &ShaderClass,
    primitive_topology: wgpu::PrimitiveTopology,
    vertex_format: VertexFormat,
    color_format: wgpu::TextureFormat,
    depth_format: Option<wgpu::TextureFormat>,
    depth_bias: i32,
    force_two_sided: bool,
    occlusion_mask: Option<OcclusionMaskLayer>,
) -> PipelineKey {
    let topology_id = match primitive_topology {
        wgpu::PrimitiveTopology::TriangleList => 0,
        wgpu::PrimitiveTopology::LineList => 1,
        wgpu::PrimitiveTopology::TriangleStrip => 2,
        _ => 0,
    };
    let vertex_format_id = match vertex_format {
        VertexFormat::Basic => 0,
        VertexFormat::Skinned => 1,
        VertexFormat::Line => 2,
        VertexFormat::ProjectedShroudBasic => 3,
        VertexFormat::ProjectedShroudSkinned => 4,
    };
    let variant = shader_variant(vertex_format, shader);
    let alpha_test = shader.get_alpha_test() == AlphaTestType::Enable;
    let blend = create_blend_state_from_shader(shader);
    let bias_state = if depth_bias != 0 {
        wgpu::DepthBiasState {
            constant: depth_bias,
            slope_scale: 0.0,
            clamp: 0.0,
        }
    } else {
        wgpu::DepthBiasState::default()
    };
    let depth_format = depth_format.unwrap_or(ww3d_gpu::SCENE_DEPTH_FORMAT);
    let mut depth_stencil =
        create_depth_stencil_state_from_shader(shader, depth_format, bias_state);
    if let Some(layer) = occlusion_mask {
        layer.depth_stencil(&mut depth_stencil);
    }
    PipelineKey {
        compact_skin: false,
        shader_variant: variant as u8,
        alpha_test,
        blend: canonical_blend_key(&blend),
        depth_write: depth_stencil.depth_write_enabled.unwrap_or(false),
        depth_compare: compare_function_id(
            depth_stencil.depth_compare.unwrap_or(wgpu::CompareFunction::Always),
        ),
        cull_back: !force_two_sided
            && shader.get_cull_mode()
                == crate::rendering::shader_system::shader::CullModeType::Enable,
        primitive_topology: topology_id,
        vertex_format: vertex_format_id,
        color_format,
        depth_format,
        depth_bias,
        occlusion_mask,
    }
}

/// Create WGPU blend state from shader configuration with validation and fallback logic
///
/// Reference: GeneralsMD/Code/Libraries/Source/WWVegas/WW3D2/shader.cpp lines 438-463
///
/// This function mirrors the C++ Apply() method's blend state logic:
/// 1. Extract source and destination blend functions from shader bits
/// 2. Check if color mask is disabled (forces ZERO, ONE for safety)
/// 3. Apply blend enable logic: blending is enabled if (src != ONE || dst != ZERO)
/// 4. Handle alpha channel separately from color channels
///
/// # Validation Rules (from C++ lines 455-463)
/// - If color mask is disabled: force src=ZERO, dst=ONE to prevent writes
/// - If src==ONE and dst==ZERO: blending is considered disabled (opaque)
/// - Otherwise: blending is enabled
fn create_blend_state_from_shader(shader: &ShaderClass) -> wgpu::BlendState {
    let mut src_func = shader.get_src_blend_func();
    let mut dst_func = shader.get_dst_blend_func();

    // Validation: If color mask is disabled, force safe blend mode
    // Reference: shader.cpp lines 442-446
    if shader.get_color_mask() == crate::rendering::shader_system::shader::ColorMaskType::Disable {
        src_func = SrcBlendFuncType::Zero;
        dst_func = DstBlendFuncType::One;
    }

    // Convert source blend function to WGPU
    let src = match src_func {
        SrcBlendFuncType::Zero => wgpu::BlendFactor::Zero,
        SrcBlendFuncType::One => wgpu::BlendFactor::One,
        SrcBlendFuncType::SrcAlpha => wgpu::BlendFactor::SrcAlpha,
        SrcBlendFuncType::InvSrcAlpha => wgpu::BlendFactor::OneMinusSrcAlpha,
        _ => {
            // Fallback for invalid values
            log::warn!("Invalid source blend function, defaulting to One");
            wgpu::BlendFactor::One
        }
    };

    // Convert destination blend function to WGPU
    let dst = match dst_func {
        DstBlendFuncType::Zero => wgpu::BlendFactor::Zero,
        DstBlendFuncType::One => wgpu::BlendFactor::One,
        DstBlendFuncType::SrcColor => wgpu::BlendFactor::Src,
        DstBlendFuncType::InvSrcColor => wgpu::BlendFactor::OneMinusSrc,
        DstBlendFuncType::SrcAlpha => wgpu::BlendFactor::SrcAlpha,
        DstBlendFuncType::InvSrcAlpha => wgpu::BlendFactor::OneMinusSrcAlpha,
        _ => {
            // Fallback for invalid values
            log::warn!("Invalid destination blend function, defaulting to Zero");
            wgpu::BlendFactor::Zero
        }
    };

    // Check if blending should be enabled
    // Reference: shader.cpp lines 455-463
    // "if(sf != D3DBLEND_ONE || df != D3DBLEND_ZERO) { blendOn = TRUE; }"
    let blend_enabled = src != wgpu::BlendFactor::One || dst != wgpu::BlendFactor::Zero;

    if !blend_enabled {
        // Opaque rendering: use REPLACE blend mode
        wgpu::BlendState::REPLACE
    } else {
        // Transparent rendering: configure blend state
        wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: src,
                dst_factor: dst,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                // Alpha channel typically uses same factors as color
                // but could be configured differently for special effects
                src_factor: src,
                dst_factor: dst,
                operation: wgpu::BlendOperation::Add,
            },
        }
    }
}

/// Gates the WGSL alpha-test discard on the authored ShaderClass ALPHATEST bit.
///
/// C++ parity: `ShaderClass::Apply` enables `D3DRS_ALPHATESTENABLE` only when
/// `Get_Alpha_Test() != ALPHATEST_DISABLE` (GeneralsMD shader.cpp:998) with a
/// 0x60 reference (shader.cpp:427); the default device state is
/// ALPHATESTENABLE=FALSE / ALPHAREF=0 (dx8wrapper.cpp:3682/3688). Materials
/// without the bit compile with a 0.0 threshold so the
/// `final_alpha < alpha_threshold` discard in alpha.wgsl/decal.wgsl can never
/// fire (default no-discard); materials with the bit keep the 96/255 reference.
pub fn gate_alpha_test_discard(
    shader: &ShaderClass,
    source: std::borrow::Cow<'static, str>,
) -> std::borrow::Cow<'static, str> {
    if shader.get_alpha_test() == AlphaTestType::Enable {
        return source;
    }
    // On a tile GPU a discard instruction alone can inhibit early depth
    // rejection, even when a clamped alpha cannot fail a zero threshold.
    // Keep cutouts unchanged. Remove only the known solid mesh test.
    const MESH_TEST: &str = "if final_alpha < (96.0 / 255.0) * alpha_override {\n        discard;\n    }";
    if source.contains(MESH_TEST) {
        std::borrow::Cow::Owned(source.replacen(MESH_TEST, "", 1))
    } else if source.contains("96.0 / 255.0") {
        std::borrow::Cow::Owned(source.replacen("96.0 / 255.0", "0.0", 1))
    } else {
        source
    }
}

fn to_compare_func(cmp: DepthCompareType) -> wgpu::CompareFunction {
    match cmp {
        DepthCompareType::Never => wgpu::CompareFunction::Never,
        DepthCompareType::Less => wgpu::CompareFunction::Less,
        DepthCompareType::Equal => wgpu::CompareFunction::Equal,
        DepthCompareType::Lequal => wgpu::CompareFunction::LessEqual,
        DepthCompareType::Greater => wgpu::CompareFunction::Greater,
        DepthCompareType::Notequal => wgpu::CompareFunction::NotEqual,
        DepthCompareType::Gequal => wgpu::CompareFunction::GreaterEqual,
        DepthCompareType::Always => wgpu::CompareFunction::Always,
        _ => wgpu::CompareFunction::LessEqual,
    }
}


fn create_depth_stencil_state_from_shader(
    shader: &ShaderClass,
    format: wgpu::TextureFormat,
    bias: wgpu::DepthBiasState,
) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format,
        depth_write_enabled: Some(shader.get_depth_mask() == DepthMaskType::Enable),
        depth_compare: Some(to_compare_func(shader.get_depth_compare())),
        stencil: wgpu::StencilState::default(),
        bias,
    }
}
