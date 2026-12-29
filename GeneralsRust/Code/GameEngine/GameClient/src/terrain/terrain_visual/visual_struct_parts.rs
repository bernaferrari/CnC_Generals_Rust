struct TerrainSources {
    terrain_definitions: TerrainDefinitionOwner,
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
    /// Rule set for procedural texture selection
    texture_rules: Vec<TextureRule>,
    /// Resolved material IDs in authored class order, including missing art.
    source_class_texture_ids: Vec<Option<TextureId>>,
    source_class_texture_revision: Option<Arc<u64>>,
}

struct TerrainMetrics {
    /// Performance statistics
    stats: TerrainStats,
    /// Opt-in fixed-camera comparison with the C++ 32-cell terrain buffers.
    terrain_metrics_enabled: bool,
    terrain_metrics_frame: u32,
}

pub struct SkyboxResources {
    /// Sky visibility belongs to this receiving terrain presentation.
    skybox_enabled: bool,
    /// Failed face lookups belong to this visual's mounted assets.
    missing_skybox_textures: HashSet<String>,
    /// Preferred face and horizontal fallback from this visual's view matrix.
    skybox_view_faces: (usize, usize),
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
    /// Shared by all opaque chunks and authored extra-blend draws.
    pub sky: generals_sim::sky::Sky,
    pub bolt: [f32; 4],
}

struct TerrainViewport {
    /// Current LOD setting
    lod_setting: TerrainVisualLOD,
    scene_quality: TerrainQuality,
    /// Current oversize amount (in tiles).
    oversize_amount: i32,
    /// Current terrain draw dimensions in map samples.
    draw_width: i32,
    draw_area_minimum: Option<DrawAreaMinimum>,
    draw_height: i32,
    /// Current terrain draw origin in map samples.
    draw_origin_x: i32,
    draw_origin_y: i32,
    flat_lod_meshes: Vec<GpuRoadMesh>,
}

struct RoadSurfaces {
    impact_road_segments: Vec<RuntimeRoadVisualSegment>,
    road_impact_surfaces: RoadImpactSurfaces,
    /// Road rendering system
    road_system: RoadSystem,
    /// Authored road art frozen from this visual's receiving session.
    road_presentation: game_engine::common::ini::ini_road::TerrainRoadPresentation,
    road_pipeline: Option<wgpu::RenderPipeline>,
    placement_road_pipelines: Option<[wgpu::RenderPipeline; 2]>,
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
    /// Cached GPU meshes for visible road surfaces.
    road_meshes: Vec<GpuLitRoadMesh>,
    road_light_revision: u64,
    pending_road_textures: Vec<String>,
}

struct WaterSurfaces {
    /// Water rendering system
    water_system: WaterSystem,
    /// Water GameData supplied by this visual's world.
    water_rules: game_engine::common::ini::ini_game_data::TerrainWaterRules,
    /// Effective Water.ini values supplied by the same receiving world.
    water_presentation: game_engine::common::ini::ini_water::WaterPresentation,
    /// Last logic frame the water update ran for (one client frame each).
    last_water_frame: Option<u32>,
    /// Water grid enabled
    water_grid_enabled: bool,
    /// Static water handle
    grid_water_handle: WaterHandle,
    /// CPU water-grid state.
    water_grid: WaterGridCpuState,
    /// Global C++-style water plane rendered for the active map.
    water_plane: Option<GpuWaterPlane>,
    water_plane_inputs: Option<SeaPlaneInputs>,
    shoreline_meshes: Vec<GpuWaterPlane>,
    water_grid_mesh: Option<GpuWaterPlane>,
    polygon_water_meshes: Vec<GpuWaterPlane>,
}

struct TerrainTracks {
    /// Terrain track rendering system.
    terrain_tracks: TerrainTracksRenderObjClassSystem,
    imprint_pipelines: Option<[wgpu::RenderPipeline; 2]>,
    imprints: Vec<ScorchImprint>,
    still: bool,
    tank_track_pipeline: Option<wgpu::RenderPipeline>,
    tank_track_draws: TankTrackDraws,
    smudge_mesh: Option<GpuRoadMesh>,
}

struct WaterEffects {
    /// C++ `WaterTracksRenderSystem` ship-wake / shore-wave tracks.
    water_tracks: crate::terrain::WaterTracksRenderSystem,
    /// Last CPU flush from `WaterTracksRenderSystem::flush` (live water record).
    last_water_tracks_flush: crate::terrain::WaterTracksFlush,
    /// Camera-local pressure samples for the current draw.
    surface_wakes: flow_grid::Sources,
    surface_history: SurfaceHistory,
    /// Shared X, local water elevation, Z and radius for terrain, water and models.
    coastal_rocks: [[f32; 4]; 8],
    /// Enhanced sinking hulls: site and phase pairs for the water shader.
    sink_rings: [[f32; 4]; 16],
    water_bursts: [[f32; 4]; 8],
    /// Uploaded C++ `WaterTracksRenderSystem::flush` geometry.
    water_track_meshes: Vec<GpuWaterPlane>,
    water_track_index_buffer: Option<WaterTrackIndexBuffer>,
}

struct TerrainLightingState {
    /// Sun direction for lighting
    sun_direction: Vec3,
    /// Sun color
    sun_color: [f32; 3],
    /// Ambient lighting color
    ambient_color: [f32; 3],
    /// A complete terrain-light snapshot takes precedence over preview lights.
    has_admitted_static_lighting: bool,
    dynamic_lights: Arc<[DisplayDynamicLight]>,
    dynamic_light_revision: u64,
    fog_color: [f32; 3],
    /// Fog start distance
    fog_start: f32,
    /// Fog end distance
    fog_end: f32,
    /// Last frame had `createLightPulse` scene lights (force one static restore).
    had_dynamic_lights: bool,
}

struct PlacementGrid {
    /// Fog color
    build_grid: [f32; 9],
    grid_tiles: [u32; 16],
    grid_row: [f32; 4],
    /// CPU terrain bib records passed through W3DTerrainVisual.
    terrain_bibs: Vec<TerrainBibRecord>,
    /// CPU construction-clearing requests passed through W3DTerrainVisual.
    construction_removals: Vec<TerrainConstructionRemoval>,
    bib_meshes: Vec<GpuRoadMesh>,
}

#[derive(Default)]
struct TerrainClock {
    /// Accumulated time for simple day/night effects
    time: f32,
    /// Interpolated tick supplied for the next native draw.
    display_tick: Option<f64>,
    /// Last displayed tick and elapsed unpaused ticks. Keep subframes precise.
    animation_clock: Option<(f64, f64)>,
}

#[derive(Default)]
struct TerrainDevice {
    /// WGPU rendering resources
    device: Option<Arc<wgpu::Device>>,
    queue: Option<Arc<wgpu::Queue>>,
    /// Terrain uniform buffer
    uniform_buffer: Option<Buffer>,
    terrain_uniforms_uploaded: Option<TerrainUniforms>,
    terrain_pipeline: Option<GroundPipelines>,
    single_top_pipelines: Option<GroundPipelines>,
    terrain_depth_pipeline: Option<wgpu::RenderPipeline>,
    terrain_alpha_pipeline: Option<wgpu::RenderPipeline>,
    /// Camera bind group layout used by the terrain pipeline
    terrain_camera_bind_group_layout: Option<Arc<wgpu::BindGroupLayout>>,
    /// Texture bind group layout used by the terrain pipeline
    /// Camera bind group providing view/projection matrices
    terrain_camera_bind_group: Option<wgpu::BindGroup>,
    /// Terrain texture sampler used by the shader
    terrain_sampler: Option<wgpu::Sampler>,
    /// Current terrain sampler mode mirrored from GlobalData settings.
    terrain_sampler_mode: Option<TerrainSamplerMode>,
}

struct TreeRendering {
    /// Terrain shaders
    meadow: Option<Meadow>,
    grass_enabled: bool,
    tree_pipeline: Option<wgpu::RenderPipeline>,
    tree_decal_texture_requested: bool,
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
}

struct WaterPipelines {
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
    water_named_bind_groups: HashMap<String, NamedWaterBind>,
}

struct TerrainOverlays {
    shroud_gpu: ShroudGpuState,
    ground_memory_gpu: GroundMemoryGpuState,
    projected_shadow_gpu: Option<ProjectedShadowGpu>,
    /// Road geometry or its static lighting needs a full overlay rebuild.
    overlay_gpu_meshes_dirty: bool,
    /// Last extra-blend overlay staged/uploaded for the GPU terrain pass.
    /// Last CPU extra-blend draw mesh (two triangles per tile).
    /// GPU extra-blend overlay vertex buffer (second 3-way pass).
    /// GPU extra-blend overlay index buffer.
    /// Draw window and classes of the current extra-blend upload.
    /// Alpha-blend overlay pipeline (depth write off). Falls back to terrain.
    /// Shipped draw-counter incremented by `extra_blend_draw` / `record_extra_blend_pass`.
    /// Shore/bib/track/snow/smudge/water-area CPU overlay state.
    overlay: OverlayGpuState,
}

struct BridgeSurfaces {
    bridge_pipeline: Option<wgpu::RenderPipeline>,
    /// Cached GPU meshes for W3D sectional/fixed bridges.
    bridge_meshes: Vec<GpuRoadMesh>,
    bridge_decks: bridge_model::BridgeDecks,
}

struct ScorchRendering {
    pipeline: Option<wgpu::RenderPipeline>,
    /// True once the scorch texture search found nothing for the current
    /// wanted name.
    texture_search_exhausted: bool,
    /// Cached GPU mesh for C++ terrain scorch marks.
    meshes: Vec<GpuRoadMesh>,
    /// Logical marks belong to this native terrain receiver.
    scorches: TerrainScorchBuffer,
    /// Bind group 1: `EXScorch01.tga` (C++ `ScorchTextureClass`).
    texture: Option<Texture>,
    sampler: Option<Sampler>,
    texture_bind_group: Option<BindGroup>,
    texture_name: String,
    texture_is_fallback: bool,
}

struct SnowRendering {
    /// C++ W3DSnow _PresetAlphaShader DEPTH_WRITE_DISABLE.
    pipeline: Option<wgpu::RenderPipeline>,
    /// True once the snow texture search found nothing for the current
    /// wanted name; retried only when the Weather.ini name changes.
    texture_search_exhausted: bool,
    mesh: SnowMesh,
    texture: Option<Texture>,
    sampler: Option<Sampler>,
    texture_bind_group: Option<BindGroup>,
    texture_name: String,
    texture_is_fallback: bool,
}

struct GroundTextures {
    /// Terrain textures
    heightmap_texture: Option<Texture>,
    blend_texture: Option<Texture>,
    detail_textures: Vec<Texture>,
    quilt: Option<GroundQuilt>,
    ground_resources: Option<GroundResources>,
    /// Map tiles, classes or their pictures changed since it was woven.
    quilt_stale: bool,
    /// Shared visible-terrain texture set used to keep adjacent chunks on the same slot map.
    /// Selected slot set keyed by the texture-registry lookup revision, so
    /// steady frames skip re-ranking classes and re-walking texture rules.
    stable_texture_ids_cache: Option<(usize, [TextureId; MAX_TEXTURES_PER_CHUNK])>,
    /// Receiving world's GameData setting, retained for the draw-time gate.
    use_3way_terrain_blends: i32,
    /// C++ `m_extraBlendTilePositions` packed as `i | (j << 16)`.
    extra_blend_tile_positions: Vec<u32>,
}

#[derive(Default)]
struct TerrainObjects {
    /// Seismic simulation
    seismic_simulations: Vec<SeismicSimulationNode>,
    /// CPU terrain prop records passed through W3DTerrainVisual.
    terrain_props: Vec<TerrainPropRecord>,
    prop_meshes: Vec<GpuRoadMesh>,
    native_prop_models: bool,
}
