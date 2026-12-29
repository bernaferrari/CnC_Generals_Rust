// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

/// Depth attachment format for every terrain_visual render pipeline.
///
/// All pass call sites that record terrain draws bind this same depth texture:
/// Main's "main terrain pass" (`pipeline_prewarm.rs`, ww3d frame
/// `depth_view_arc()`), GameClient `Display` (`display.rs` `depth_view`,
/// `Depth32Float`), and the W3D renderer forward/depth-prepass views
/// (`w3d/renderer.rs`, `Depth32Float`). wgpu validates each `set_pipeline`
/// against the live attachment, so a pipeline authored with
/// `Depth24PlusStencil8` fatals on first use ("Render pipeline targets are
/// incompatible with render pass"). Keep the formats identical.
pub(super) const TERRAIN_PIPELINES_DEPTH_FORMAT: wgpu::TextureFormat = ww3d_gpu::SCENE_DEPTH_FORMAT;

#[derive(Clone)]
struct GroundPipelines {
    undisturbed: wgpu::RenderPipeline,
    marked: wgpu::RenderPipeline,
    wake: wgpu::RenderPipeline,
}

impl GroundPipelines {
    fn for_activity(&self, activity: flow_grid::GroundActivity) -> &wgpu::RenderPipeline {
        use flow_grid::GroundActivity::*;
        match activity {
            Undisturbed => &self.undisturbed,
            Marked => &self.marked,
            Wake => &self.wake,
        }
    }
}

/// Main terrain visual implementation matching C++ TerrainVisual
enum TerrainDefinitionOwner {
    Standalone(Arc<ini_terrain::TerrainTypes>),
    Admitted(Arc<ini_terrain::TerrainTypes>),
}
impl TerrainDefinitionOwner {
    fn catalog(&self) -> &ini_terrain::TerrainTypes {
        match self {
            Self::Standalone(catalog) | Self::Admitted(catalog) => catalog,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct RoadImpactSurfaces {
    scale: f32,
    border: i32,
    width: usize,
    height: usize,
    cells: Vec<Option<crate::terrain::scorch_mesh::ImpactSurface>>,
}

impl RoadImpactSurfaces {
    fn rasterize(map: &HeightMap, segments: &[RuntimeRoadVisualSegment]) -> Self {
        let width = map.width as usize;
        let height = map.height as usize;
        if segments.is_empty() || width == 0 || height == 0 {
            return Self::default();
        }
        let scale = if map.scale.is_finite() && map.scale.abs() > f32::EPSILON {
            map.scale
        } else {
            generals_sim::terrain::MAP_XY_FACTOR
        };
        let mut surfaces = Self {
            scale,
            border: map.border_size,
            width,
            height,
            cells: vec![None; width.saturating_mul(height)],
        };
        let border = map.border_size as f32;
        let limit = Vec2::new(width as f32, height as f32);
        for segment in segments {
            let a = Vec2::new(segment.start[0], segment.start[2]);
            let b = Vec2::new(segment.end[0], segment.end[2]);
            let radius = segment.width * 0.5;
            let axis = b - a;
            let len_sq = axis.length_squared();
            if !len_sq.is_finite() || len_sq <= 0. || !radius.is_finite() || radius <= 0. {
                continue;
            }
            let material = crate::terrain::scorch_mesh::ImpactSurface::from_tile(&segment.template_name);
            let tile = |p: Vec2| (p / scale + border).clamp(Vec2::ZERO, limit);
            let lo = tile(a.min(b) - radius).floor().as_ivec2();
            let hi = tile(a.max(b) + radius).ceil().as_ivec2();
            for row in lo.y..hi.y {
                for col in lo.x..hi.x {
                    let p = (Vec2::new(col as f32, row as f32) + Vec2::splat(0.5 - border)) * scale;
                    let t = ((p - a).dot(axis) / len_sq).clamp(0., 1.);
                    if p.distance_squared(a + axis * t) <= radius * radius {
                        surfaces.cells[row as usize * width + col as usize] = Some(material);
                    }
                }
            }
        }
        surfaces
    }

    fn at(&self, x: f32, y: f32) -> Option<crate::terrain::scorch_mesh::ImpactSurface> {
        if self.width == 0 || self.height == 0 || self.scale.abs() <= f32::EPSILON {
            return None;
        }
        let col = (x / self.scale).floor() as i32 + self.border;
        let row = (y / self.scale).floor() as i32 + self.border;
        if col < 0 || row < 0 || col >= self.width as i32 || row >= self.height as i32 {
            return None;
        }
        self.cells
            .get(row as usize * self.width + col as usize)
            .copied()
            .flatten()
    }
}

include!("visual_struct_parts.rs");

pub struct TerrainVisualImpl {
    sources: TerrainSources,
    /// Configuration settings
    config: TerrainConfig,
    metrics: TerrainMetrics,
    /// Terrain enabled/disabled
    enabled: bool,
    pub skybox: SkyboxResources,
    viewport: TerrainViewport,
    roads: RoadSurfaces,
    water: WaterSurfaces,
    tracks: TerrainTracks,
    water_fx: WaterEffects,
    lighting: TerrainLightingState,
    placement: PlacementGrid,
    clock: TerrainClock,
    gpu: TerrainDevice,
    vegetation: TreeRendering,
    water_gpu: WaterPipelines,
    overlays: TerrainOverlays,
    bridges: BridgeSurfaces,
    scorch: ScorchRendering,
    snow: SnowRendering,
    ground: GroundTextures,
    objects: TerrainObjects,
    /// Cached GPU meshes for terrain chunks
    chunk_meshes: HashMap<ChunkId, GpuChunkMesh>,
}

#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    not(target_feature = "atomics")
))]
// SAFETY: wasm32-only. The wgpu `Buffer`/`Texture`/`Sampler`/`BindGroup`
// fields are `Rc`-like and `!Send` on the web backend, but wasm32 has no
// threads, so the handles can never move to or be observed from another
// thread. The legacy global Mutex needs Send until the renderer is
// instance-owned; `Sync` is intentionally not claimed. Native keeps auto traits.
unsafe impl Send for TerrainVisualImpl {}

impl ChunkLightMode {
    fn bake(
        self,
        vertex: &TerrainVertex,
        base: [f32; 4],
        lights: &[DisplayDynamicLight],
    ) -> [f32; 4] {
        match self {
            Self::Static => base,
            // An out-of-range scene still round-trips through packed BGRA.
            Self::Quantized => bgra_u32_to_rgba_f32(do_the_dynamic_light(
                [0.0; 3],
                [0.0; 3],
                rgba_f32_to_bgra_u32(base),
                &[],
            )),
            Self::PossiblyLit => TerrainVisualImpl::bake_terrain_vertex_dynamic_light(
                vertex.position,
                vertex.normal,
                base,
                lights,
            ),
        }
    }
}

struct DrawAreaMinimum {
    bounds: [i32; 4],
    height: f32,
}

// Terrain vertices are stored in tile order. Keep a conservative box per
// short run so one pulse doesn't require shading the entire visible chunk.
struct LightRun {
    bounds: Option<ChunkLightBounds>,
    mode: ChunkLightMode,
}

impl LightRun {
    const LEN: usize = 128;

    fn build(vertices: &[TerrainVertex]) -> Vec<Self> {
        vertices.chunks(Self::LEN).map(|run| Self {
            bounds: ChunkLightBounds::new(run),
            mode: ChunkLightMode::Static,
        }).collect()
    }

    fn update(
        runs: &mut [Self],
        vertices: &mut [TerrainVertex],
        bases: &[[f32; 4]],
        lights: &[DisplayDynamicLight],
    ) -> std::ops::Range<usize> {
        let mut first = vertices.len();
        let mut end = 0;
        let mut local = Vec::new();
        for (index, (run, block)) in runs.iter_mut().zip(vertices.chunks_mut(Self::LEN)).enumerate() {
            let mode = ChunkLightMode::for_scene(run.bounds.as_ref(), lights);
            if mode == run.mode && mode != ChunkLightMode::PossiblyLit {
                continue;
            }
            run.mode = mode;
            // Preserve the original addition order and the packed-color
            // round trip even when no light reaches this run.
            let relevant = if mode == ChunkLightMode::PossiblyLit && lights.len() > 1
                && let Some(bounds) = &run.bounds
            {
                local.clear();
                local.extend(lights.iter().filter(|l| bounds.can_be_lit_by(l)).cloned());
                &local[..]
            } else {
                lights
            };
            for (offset, vertex) in block.iter_mut().enumerate() {
                let i = index * Self::LEN + offset;
                let color = mode.bake(vertex, bases[i], relevant);
                if vertex.color.map(f32::to_bits) != color.map(f32::to_bits) {
                    vertex.color = color;
                    first = first.min(i);
                    end = i + 1;
                }
            }
        }
        first.min(end)..end
    }
}

struct GpuChunkMesh {
    indices: Vec<u32>,
    meadow: Option<MeadowPatches>,
    vertex_buffer: Buffer,
    index_buffer: Buffer,
    index_count: u32,
    batches: Vec<GpuTerrainBatch>,
    revision: u64,
    /// Preserve the final static restore if this mesh leaves the draw window.
    uploaded_with_dynamic_lights: bool,
    dynamic_light_revision: u64,
    light_bounds: Option<ChunkLightBounds>,
    light_runs: Vec<LightRun>,
    light_mode: ChunkLightMode,
    /// CPU copy of `vertex_buffer`, refilled in place when only the dynamic
    /// lights change (C++ `doTheDynamicLight` relocks the same VB).
    vertices: Vec<TerrainVertex>,
    /// Per-vertex static diffuse (`getStaticDiffuse`) before dynamic lights.
    static_colors: Vec<[f32; 4]>,
}

struct GpuTerrainBatch {
    /// Every cell of the span is level enough to skip the side projections.
    single_top: bool,
    indices: std::ops::Range<u32>,
}

#[derive(PartialEq, Eq)]
struct SeaPlaneInputs {
    bounds: [u32; 5],
    diffuse: u32,
}

struct GpuWaterPlane {
    vertex_buffer: Buffer,
    vertex_byte_range: Option<std::ops::Range<wgpu::BufferAddress>>,
    index_buffer: Buffer,
    index_count: u32,
    texture_name: String,
    jba: bool,
    /// C++ drawRiverWater (setupJbaWaterShader + river pixel shader) when true;
    /// drawTrapezoidWater (setupFlatWaterShader + trapezoid pixel shader) when false.
    river: bool,
}

#[derive(Default)]
struct SnowMesh {
    staging: Vec<OverlayGpuVertex>,
    vertex_buffer: Option<Buffer>,
    index_buffer: Option<Buffer>,
    index_count: u32,
}

impl GpuWaterPlane {
    fn vertex_slice(&self) -> wgpu::BufferSlice<'_> {
        match &self.vertex_byte_range {
            Some(range) => self.vertex_buffer.slice(range.clone()),
            None => self.vertex_buffer.slice(..),
        }
    }
}

/// Immutable topology whose exact prefix can serve shorter wake runs.
struct WaterTrackIndexBuffer {
    indices: Box<[u32]>,
    buffer: Buffer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RoadDiffuseMode {
    Compatibility,
    AuthoredRoad,
}

struct ScorchImprint {
    mark: crate::terrain::scorch_mesh::ImpactFootprint,
    source: BindGroup,
    material: BindGroup,
}

struct GpuRoadMesh {
    vertex_buffer: Buffer,
    index_buffer: Buffer,
    index_count: u32,
    /// Empty for overlays that use a separate bind group (bibs, scorch, tracks).
    texture_name: String,
    texture_key: Box<str>,
    diffuse_mode: RoadDiffuseMode,
    /// Faction-bib split (C++ renderBibs W3DBibBuffer.cpp:404-412): highlight
    /// bibs draw with the TBRedBib.tga bind group after the normal TBBib set.
    bib_highlight: bool,
}

impl GpuRoadMesh {
    fn set_texture_name(&mut self, name: String) {
        self.texture_key = name.to_ascii_lowercase().into_boxed_str();
        self.texture_name = name;
    }
}

struct GpuLitRoadMesh {
    draw: GpuRoadMesh,
    lighting: RoadVertexLighting,
    /// Persistent relight ping-pong: two passes encoded before one submit may
    /// reference the last two lighting states, so relights alternate slots
    /// and refill in place instead of allocating a fresh buffer every time.
    relight_slots: [Option<Buffer>; 2],
    relight_slot: usize,
}

struct GpuTreeMesh {
    vertex_buffer: Buffer,
    dynamic_vertex_buffer: Buffer,
    index_buffer: Buffer,
    index_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TerrainSamplerMode {
    texture_lod_bias: u32,
}

impl TerrainSamplerMode {
    fn current() -> Self {
        let texture_lod_bias = get_global_data()
            .map(|global_data| {
                let data = global_data.read();
                data.texture_reduction_factor.clamp(0, 4) as u32
            })
            .unwrap_or(0);

        Self { texture_lod_bias }
    }

    fn to_descriptor(self) -> SamplerDescriptor<'static> {
        SamplerDescriptor {
            label: Some("Terrain Texture Sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            lod_min_clamp: self.texture_lod_bias as f32,
            lod_max_clamp: 32.0,
            ..Default::default()
        }
    }
}

const DEFAULT_TERRAIN_COLORS: [[u8; 4]; 4] = [
    [60, 120, 60, 255],   // Grass
    [120, 120, 120, 255], // Cliff
    [80, 80, 80, 255],    // Missing/neutral (was snow-white scraps)
    [194, 162, 96, 255],  // Sand
];

const NORMAL_DRAW_WIDTH: i32 = 129;
const NORMAL_DRAW_HEIGHT: i32 = 129;
const OVERSIZE_TILES_STEP: i32 = 32;
const MAX_OVERSIZE_TILES: i32 = 4;

// Texture-class slots bound for the terrain (the 16 sampled textures every
// wgpu backend guarantees per stage). C++ composes every class into one atlas;
// four blend weights per vertex index into these slots.
const MAX_TEXTURES_PER_CHUNK: usize = 16;

fn matrix4_to_array(matrix: &Mat4) -> [[f32; 4]; 4] {
    matrix.to_cols_array_2d()
}
