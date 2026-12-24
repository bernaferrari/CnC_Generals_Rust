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

pub struct TerrainVisualImpl {
    terrain_definitions: TerrainDefinitionOwner,
    /// Configuration settings
    config: TerrainConfig,

    /// Performance statistics
    stats: TerrainStats,

    /// Terrain enabled/disabled
    enabled: bool,

    /// Sky visibility belongs to this receiving terrain presentation.
    skybox_enabled: bool,
    /// Failed face lookups belong to this visual's mounted assets.
    missing_skybox_textures: HashSet<String>,
    /// Preferred face and horizontal fallback from this visual's view matrix.
    skybox_view_faces: (usize, usize),

    /// Current LOD setting
    lod_setting: TerrainVisualLOD,

    /// Terrain filename
    filename: String,

    /// Terrain definition sources currently loaded
    loaded_terrain_sources: Vec<PathBuf>,

    /// Height map data
    height_map: Option<HeightMap>,

    /// Chunk management system
    chunk_manager: ChunkManager,

    /// Texture management
    texture_system: TerrainTextures,

    /// C++ WorldHeightMap source tile data used for terrain color/radar sampling.
    source_tiles: Vec<Option<TileData>>,
    /// C++ `m_textureClasses` — firstTile/numTiles/name for getTextureClassFromNdx.
    source_tile_classes: Vec<TerrainSourceTileClass>,
    source_surfaces: Vec<crate::terrain::scorch_mesh::ImpactSurface>,
    impact_road_segments: Vec<RuntimeRoadVisualSegment>,
    road_impact_surfaces: RoadImpactSurfaces,
    /// Tile placement ranking, invalidated when the map or class metadata changes.
    /// Texture IDs stay live so late asset hydration can change slot selection.
    ranked_source_tile_classes: Option<Vec<usize>>,
    #[cfg(test)]
    texture_class_rank_builds: usize,
    /// Parallel to `source_tiles`: `true` where the real `Art/Terrain` TGA
    /// did not resolve. C++ `WorldHeightMap::getTerrainColorAt` samples real tile
    /// art only (WorldHeightMap.cpp:2347-2356); the radar paint source uses
    /// this to report missing art instead of sampling hash placeholders.
    stand_in_source_tiles: Vec<bool>,

    /// Water rendering system
    water_system: WaterSystem,
    /// Water GameData supplied by this visual's world.
    water_rules: game_engine::common::ini::ini_game_data::TerrainWaterRules,
    /// Effective Water.ini values supplied by the same receiving world.
    water_presentation: game_engine::common::ini::ini_water::WaterPresentation,

    /// Road rendering system
    road_system: RoadSystem,
    /// Authored road art frozen from this visual's receiving session.
    road_presentation: game_engine::common::ini::ini_road::TerrainRoadPresentation,

    /// Terrain track rendering system.
    terrain_tracks: TerrainTracksRenderObjClassSystem,
    /// C++ `WaterTracksRenderSystem` ship-wake / shore-wave tracks.
    water_tracks: crate::terrain::WaterTracksRenderSystem,
    /// Last CPU flush from `WaterTracksRenderSystem::flush` (live water record).
    last_water_tracks_flush: crate::terrain::WaterTracksFlush,

    /// Sun direction for lighting
    sun_direction: Vec3,
    /// Sun color
    sun_color: [f32; 3],
    /// Ambient lighting color
    ambient_color: [f32; 3],
    /// A complete terrain-light snapshot takes precedence over preview lights.
    has_admitted_static_lighting: bool,
    /// Camera-local pressure samples for the current draw.
    surface_wakes: flow_grid::Sources,
    surface_history: SurfaceHistory,
    /// Shared X, local water elevation, Z and radius for terrain, water and models.
    coastal_rocks: [[f32; 4]; 8],
    /// Enhanced sinking hulls: site and phase pairs for the water shader.
    sink_rings: [[f32; 4]; 16],
    water_bursts: [[f32; 4]; 8],
    dynamic_lights: Arc<[DisplayDynamicLight]>,
    dynamic_light_revision: u64,
    /// Fog color
    build_grid: [f32; 9],
    grid_tiles: [u32; 16],
    grid_row: [f32; 4],
    fog_color: [f32; 3],
    /// Fog start distance
    fog_start: f32,
    /// Fog end distance
    fog_end: f32,
    /// Accumulated time for simple day/night effects
    time: f32,
    /// Last logic frame that advanced `time` (C++ syncTime freeze rule).
    last_animation_frame: Option<u32>,
    /// Last logic frame the water update ran for (one client frame each).
    last_water_frame: Option<u32>,

    /// WGPU rendering resources
    device: Option<Arc<wgpu::Device>>,
    queue: Option<Arc<wgpu::Queue>>,

    /// Terrain uniform buffer
    uniform_buffer: Option<Buffer>,
    terrain_uniforms_uploaded: Option<TerrainUniforms>,

    /// Terrain shaders
    meadow_pipeline: Option<wgpu::RenderPipeline>,
    meadow_compute: Option<MeadowCompute>,
    terrain_pipeline: Option<GroundPipelines>,
    single_top_pipelines: Option<GroundPipelines>,
    terrain_depth_pipeline: Option<wgpu::RenderPipeline>,
    water_pipeline: Option<wgpu::RenderPipeline>,
    wake_pipeline: Option<wgpu::RenderPipeline>,
    water_additive_pipeline: Option<wgpu::RenderPipeline>,
    /// C++ BaseHeightMap.cpp:2456: destination-alpha-only shoreline pass.
    shoreline_alpha_pipeline: Option<wgpu::RenderPipeline>,
    /// Bind group 1: standing-water albedo + wrap sampler (C++ TWWater01.tga).
    water_texture_bind_group_layout: Option<Arc<wgpu::BindGroupLayout>>,
    water_texture: Option<Texture>,
    water_sampler: Option<Sampler>,
    water_texture_bind_group: Option<BindGroup>,
    /// True when the bound albedo is the 1x1 teal fallback.
    water_texture_is_fallback: bool,
    bound_standing_water_texture: String,
    /// True once the water texture search found nothing; the teal fallback
    /// bind group stays in place and the search is not re-run per frame.
    water_texture_search_exhausted: bool,
    water_additive_blend: bool,
    river_gpu: RiverGpuState,
    shroud_gpu: ShroudGpuState,
    ground_memory_gpu: GroundMemoryGpuState,
    water_named_bind_groups: HashMap<String, NamedWaterBind>,
    road_pipeline: Option<wgpu::RenderPipeline>,
    placement_road_pipelines: Option<[wgpu::RenderPipeline; 2]>,
    terrain_alpha_pipeline: Option<wgpu::RenderPipeline>,
    scorch_pipeline: Option<wgpu::RenderPipeline>,
    imprint_pipelines: Option<[wgpu::RenderPipeline; 2]>,
    imprints: Vec<ScorchImprint>,
    surface_detail_flags: u8,
    /// C++ W3DSnow _PresetAlphaShader DEPTH_WRITE_DISABLE.
    snow_pipeline: Option<wgpu::RenderPipeline>,
    /// Bind group 1: road albedo + repeat sampler (C++ RoadType::applyTexture).
    road_texture_bind_group_layout: Option<Arc<wgpu::BindGroupLayout>>,
    road_texture: Option<Texture>,
    road_sampler: Option<Sampler>,
    road_texture_bind_group: Option<BindGroup>,
    /// RoadType::applyTexture binds the texture of each Roads.ini type.
    road_named_bind_groups: HashMap<String, NamedRoadBind>,
    /// True when the bound albedo is the 2x2 gravel fallback, not a Roads.ini texture.
    road_texture_is_fallback: bool,
    /// True once the road texture search found nothing; the gravel fallback
    /// bind group stays in place and the search is not re-run per frame.
    road_texture_search_exhausted: bool,
    /// True once the snow texture search found nothing for the current
    /// wanted name; retried only when the Weather.ini name changes.
    snow_texture_search_exhausted: bool,
    /// True once the scorch texture search found nothing for the current
    /// wanted name.
    scorch_texture_search_exhausted: bool,
    tree_pipeline: Option<wgpu::RenderPipeline>,

    /// Terrain textures
    heightmap_texture: Option<Texture>,
    blend_texture: Option<Texture>,
    detail_textures: Vec<Texture>,
    skybox_textures: [Option<Texture>; 5],
    /// Per-face cached `(face_name, BindGroup)` so rotating the camera across
    /// N/E/S/W reuses GPU bind groups without reallocating every turn.
    skybox_face_bind_groups: [Option<(String, Arc<BindGroup>)>; 5],
    initial_skybox_texture_names: [Option<String>; 5],
    current_skybox_texture_names: [Option<String>; 5],
    skybox_background_view: Option<TextureView>,
    skybox_background_bind_group: Option<Arc<BindGroup>>,
    skybox_background_pipeline: Option<wgpu::RenderPipeline>,
    skybox_background_bind_group_layout: Option<Arc<wgpu::BindGroupLayout>>,
    skybox_sampler: Option<Sampler>,
    /// Last skybox face that produced a GPU bind (or fog fallback).
    last_skybox_face_bind: Option<String>,

    /// Seismic simulation
    seismic_simulations: Vec<SeismicSimulationNode>,

    /// Water grid enabled
    water_grid_enabled: bool,

    /// Static water handle
    grid_water_handle: WaterHandle,

    /// CPU water-grid state.
    water_grid: WaterGridCpuState,

    /// CPU terrain bib records passed through W3DTerrainVisual.
    terrain_bibs: Vec<TerrainBibRecord>,

    /// CPU terrain prop records passed through W3DTerrainVisual.
    terrain_props: Vec<TerrainPropRecord>,

    /// CPU construction-clearing requests passed through W3DTerrainVisual.
    construction_removals: Vec<TerrainConstructionRemoval>,

    /// Cached GPU meshes for terrain chunks
    chunk_meshes: HashMap<ChunkId, GpuChunkMesh>,

    /// Rule set for procedural texture selection
    texture_rules: Vec<TextureRule>,

    /// Global C++-style water plane rendered for the active map.
    water_plane: Option<GpuWaterPlane>,
    water_plane_inputs: Option<SeaPlaneInputs>,
    /// Uploaded C++ `WaterTracksRenderSystem::flush` geometry.
    water_track_meshes: Vec<GpuWaterPlane>,
    water_track_index_buffer: Option<WaterTrackIndexBuffer>,

    /// Cached GPU meshes for visible road surfaces.
    road_meshes: Vec<GpuLitRoadMesh>,
    road_light_revision: u64,
    pending_road_textures: Vec<String>,
    projected_shadow_gpu: Option<ProjectedShadowGpu>,
    tree_decal_texture_requested: bool,
    /// Cached GPU meshes for W3D sectional/fixed bridges.
    bridge_meshes: Vec<GpuRoadMesh>,
    /// Cached GPU mesh for C++ terrain scorch marks.
    scorch_meshes: Vec<GpuRoadMesh>,
    /// Logical marks belong to this native terrain receiver.
    scorches: TerrainScorchBuffer,
    /// Bind group 1: `EXScorch01.tga` (C++ `ScorchTextureClass`).
    scorch_texture: Option<Texture>,
    scorch_sampler: Option<Sampler>,
    scorch_texture_bind_group: Option<BindGroup>,
    scorch_texture_name: String,
    scorch_texture_is_fallback: bool,
    /// Last frame had `createLightPulse` scene lights (force one static restore).
    had_dynamic_lights: bool,
    /// Road geometry or its static lighting needs a full overlay rebuild.
    overlay_gpu_meshes_dirty: bool,

    /// C++ `W3DTreeBuffer` owned by the shipped wgpu terrain visual.
    tree_buffer: W3DTreeBuffer,
    grove: grove::Grove,
    /// Last CPU→GPU tree VB filled with `doLighting` (every draw/update).
    last_tree_gpu_vertices: Vec<TreeGpuVertex>,
    /// Cached GPU meshes for W3D trees.
    tree_meshes: Vec<GpuTreeMesh>,
    tree_atlas_texture: Option<wgpu::Texture>,
    /// Bind group 1: tree atlas + clamp sampler (C++ `Set_Texture(0, m_treeTexture)`).
    /// Owned separately from `road_texture_bind_group` / terrain chunk groups.
    tree_atlas_bind_group_layout: Option<Arc<wgpu::BindGroupLayout>>,
    tree_sway_uniform_buffer: Option<wgpu::Buffer>,
    tree_sway_bind_group: Option<wgpu::BindGroup>,
    tree_atlas_sampler: Option<Sampler>,
    tree_atlas_bind_group: Option<BindGroup>,

    /// Camera bind group layout used by the terrain pipeline
    terrain_camera_bind_group_layout: Option<Arc<wgpu::BindGroupLayout>>,

    /// Texture bind group layout used by the terrain pipeline
    terrain_texture_bind_group_layout: Option<Arc<wgpu::BindGroupLayout>>,

    /// Camera bind group providing view/projection matrices
    terrain_camera_bind_group: Option<wgpu::BindGroup>,

    /// Terrain texture sampler used by the shader
    terrain_sampler: Option<wgpu::Sampler>,

    /// Current terrain sampler mode mirrored from GlobalData settings.
    terrain_sampler_mode: Option<TerrainSamplerMode>,

    /// Shared by all opaque chunks and authored extra-blend draws.
    terrain_material_bind_groups: HashMap<[TextureId; MAX_TEXTURES_PER_CHUNK], BindGroup>,

    /// Shared visible-terrain texture set used to keep adjacent chunks on the same slot map.
    active_chunk_texture_ids: Option<[TextureId; MAX_TEXTURES_PER_CHUNK]>,
    /// Selected slot set keyed by the texture-registry lookup revision, so
    /// steady frames skip re-ranking classes and re-walking texture rules.
    stable_texture_ids_cache: Option<(usize, [TextureId; MAX_TEXTURES_PER_CHUNK])>,

    /// Opt-in fixed-camera comparison with the C++ 32-cell terrain buffers.
    terrain_metrics_enabled: bool,
    terrain_metrics_frame: u32,

    /// Current oversize amount (in tiles).
    oversize_amount: i32,

    /// Current terrain draw dimensions in map samples.
    draw_width: i32,
    draw_area_minimum: Option<DrawAreaMinimum>,
    draw_height: i32,

    /// Current terrain draw origin in map samples.
    draw_origin_x: i32,
    draw_origin_y: i32,

    /// Receiving world's GameData setting, retained for the draw-time gate.
    use_3way_terrain_blends: i32,

    /// C++ `m_extraBlendTilePositions` packed as `i | (j << 16)`.
    extra_blend_tile_positions: Vec<u32>,
    /// Resolved material IDs in authored class order, including missing art.
    source_class_texture_ids: Vec<Option<TextureId>>,
    source_class_texture_revision: Option<Arc<u64>>,
    /// Last extra-blend overlay staged/uploaded for the GPU terrain pass.
    extra_blend_gpu_upload: ExtraBlendGpuUpload,
    /// Last CPU extra-blend draw mesh (two triangles per tile).
    extra_blend_draw_mesh: ExtraBlendDrawMesh,
    /// GPU extra-blend overlay vertex buffer (second 3-way pass).
    extra_blend_vertex_buffer: Option<Buffer>,
    /// GPU extra-blend overlay index buffer.
    extra_blend_index_buffer: Option<Buffer>,
    extra_blend_index_count: u32,
    extra_blend_batches: Vec<GpuTerrainBatch>,
    extra_blend_vertex_count: u32,
    /// Draw window and classes of the current extra-blend upload.
    extra_blend_upload_key: Option<ExtraBlendUploadKey>,
    /// Alpha-blend overlay pipeline (depth write off). Falls back to terrain.
    extra_blend_pipeline: Option<wgpu::RenderPipeline>,
    /// Shipped draw-counter incremented by `extra_blend_draw` / `record_extra_blend_pass`.
    extra_blend_draw_count: AtomicU32,

    /// Shore/bib/track/snow/smudge/water-area CPU overlay state.
    overlay: OverlayGpuState,
    shoreline_meshes: Vec<GpuWaterPlane>,
    water_grid_mesh: Option<GpuWaterPlane>,
    polygon_water_meshes: Vec<GpuWaterPlane>,
    bib_meshes: Vec<GpuRoadMesh>,
    tank_track_pipeline: Option<wgpu::RenderPipeline>,
    tank_track_draws: TankTrackDraws,
    snow_mesh: SnowMesh,
    snow_texture: Option<Texture>,
    snow_sampler: Option<Sampler>,
    snow_texture_bind_group: Option<BindGroup>,
    snow_texture_name: String,
    snow_texture_is_fallback: bool,
    prop_meshes: Vec<GpuRoadMesh>,
    native_prop_models: bool,
    smudge_mesh: Option<GpuRoadMesh>,
    flat_lod_meshes: Vec<GpuRoadMesh>,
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

impl GpuChunkMesh {
    /// One contiguous upload, bounded by the first and last actual color change.
    fn rebake_lights(
        &mut self,
        queue: &wgpu::Queue,
        lights: &[DisplayDynamicLight],
        lights_active: bool,
        dynamic_light_revision: u64,
    ) {
        let mode = ChunkLightMode::for_scene(self.light_bounds.as_ref(), lights);
        if mode != self.light_mode || mode == ChunkLightMode::PossiblyLit {
            let dirty = LightRun::update(
                &mut self.light_runs, &mut self.vertices, &self.static_colors, lights,
            );
            if !dirty.is_empty() {
                let offset = (dirty.start * std::mem::size_of::<TerrainVertex>()) as u64;
                queue.write_buffer(&self.vertex_buffer, offset, bytemuck::cast_slice(&self.vertices[dirty]));
            }
        }
        self.light_mode = mode;
        self.uploaded_with_dynamic_lights = lights_active;
        self.dynamic_light_revision = dynamic_light_revision;
    }
}

/// Inputs of the last extra-blend overlay upload. Cell edits also request
/// a rebuild through chunk revisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ExtraBlendUploadKey {
    draw_origin: (i32, i32),
    draw_size: (i32, i32),
    texture_ids: Option<[TextureId; MAX_TEXTURES_PER_CHUNK]>,
}

struct GpuTerrainBatch {
    /// The whole span samples one material without a side projection.
    single_top: bool,
    indices: std::ops::Range<u32>,
    bind_group: BindGroup,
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
