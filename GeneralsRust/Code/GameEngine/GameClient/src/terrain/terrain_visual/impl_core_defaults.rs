// Component defaults used when constructing the owning type.

impl Default for TerrainSources {
    fn default() -> Self {
        Self {
            filename: String::new(),
            loaded_terrain_sources: Vec::new(),
            terrain_definitions: TerrainDefinitionOwner::Standalone(Arc::new(
                ini_terrain::TerrainTypes::new(),
            )),
            height_map: None,
            chunk_manager: ChunkManager::new(),
            texture_system: TerrainTextures::new(),
            source_tiles: vec![None; NUM_SOURCE_TILES],
            stand_in_source_tiles: vec![false; NUM_SOURCE_TILES],
            source_tile_classes: Vec::new(),
            source_surfaces: Vec::new(),
            ranked_source_tile_classes: None,
            #[cfg(test)]
            texture_class_rank_builds: 0,
            texture_rules: Vec::new(),
            source_class_texture_ids: Vec::new(),
            source_class_texture_revision: None,
        }
    }
}

impl Default for SkyboxResources {
    fn default() -> Self {
        Self {
            skybox_enabled: false,
            missing_skybox_textures: HashSet::new(),
            skybox_view_faces: (0, 0),
            skybox_textures: [None, None, None, None, None],
            skybox_face_bind_groups: [None, None, None, None, None],
            initial_skybox_texture_names: [None, None, None, None, None],
            current_skybox_texture_names: [None, None, None, None, None],
            skybox_background_view: None,
            skybox_background_bind_group: None,
            skybox_background_pipeline: None,
            skybox_background_bind_group_layout: None,
            skybox_sampler: None,
            last_skybox_face_bind: None,
            sky: Default::default(),
            bolt: [0.; 4],
        }
    }
}

impl Default for WaterSurfaces {
    fn default() -> Self {
        Self {
            water_system: WaterSystem::new(),
            water_rules: Default::default(),
            water_presentation: Default::default(),
            water_grid_enabled: false,
            grid_water_handle: WaterHandle(0),
            water_grid: WaterGridCpuState::default(),
            water_plane: None,
            water_plane_inputs: None,
            last_water_frame: None,
            shoreline_meshes: Vec::new(),
            water_grid_mesh: None,
            polygon_water_meshes: Vec::new(),
        }
    }
}

impl Default for WaterEffects {
    fn default() -> Self {
        Self {
            water_tracks: crate::terrain::WaterTracksRenderSystem::new(
                crate::terrain::DEFAULT_WATER_TRACK_MODULES,
            ),
            last_water_tracks_flush: crate::terrain::WaterTracksFlush::default(),
            water_track_meshes: Vec::new(),
            water_track_index_buffer: None,
            surface_wakes: Default::default(),
            surface_history: Default::default(),
            coastal_rocks: [[0.; 4]; 8],
            sink_rings: [[0.; 4]; 16],
            water_bursts: Default::default(),
        }
    }
}

impl Default for WaterPipelines {
    fn default() -> Self {
        Self {
            water_pipeline: None,
            wake_pipeline: None,
            water_additive_pipeline: None,
            shoreline_alpha_pipeline: None,
            water_texture_bind_group_layout: None,
            water_texture: None,
            water_sampler: None,
            water_texture_bind_group: None,
            water_texture_is_fallback: false,
            bound_standing_water_texture: String::new(),
            water_texture_search_exhausted: false,
            water_additive_blend: false,
            river_gpu: RiverGpuState::default(),
            water_named_bind_groups: HashMap::new(),
        }
    }
}

impl Default for RoadSurfaces {
    fn default() -> Self {
        Self {
            impact_road_segments: Vec::new(),
            road_impact_surfaces: RoadImpactSurfaces::default(),
            road_system: RoadSystem::new(),
            road_presentation: Default::default(),
            road_pipeline: None,
            placement_road_pipelines: None,
            road_texture_bind_group_layout: None,
            road_texture: None,
            road_sampler: None,
            road_texture_bind_group: None,
            road_named_bind_groups: HashMap::new(),
            road_texture_is_fallback: false,
            road_texture_search_exhausted: false,
            road_meshes: Vec::new(),
            road_light_revision: 0,
            pending_road_textures: Vec::new(),
        }
    }
}

impl Default for BridgeSurfaces {
    fn default() -> Self {
        Self {
            bridge_pipeline: None,
            bridge_meshes: Vec::new(),
            bridge_decks: bridge_model::BridgeDecks::default(),
        }
    }
}

impl Default for TerrainLightingState {
    fn default() -> Self {
        Self {
            had_dynamic_lights: false,
            sun_direction: Vec3::new(0.0, -1.0, 0.0),
            sun_color: [1.0, 0.9, 0.8],
            ambient_color: [0.2, 0.2, 0.2],
            has_admitted_static_lighting: false,
            dynamic_lights: Arc::default(),
            dynamic_light_revision: 0,
            fog_color: [0.5, 0.6, 0.7],
            // C++ SceneClass: FogEnabled(false), FogStart(0), FogEnd(1000).
            // A degenerate span (end <= start) keeps the shader from
            // distance-fogging every fragment when live lighting has
            // fog_range=None.
            fog_start: 0.0,
            fog_end: 0.0,
        }
    }
}

impl Default for PlacementGrid {
    fn default() -> Self {
        Self {
            terrain_bibs: Vec::new(),
            construction_removals: Vec::new(),
            build_grid: [0.; 9],
            grid_tiles: [0; 16],
            grid_row: [0.; 4],
            bib_meshes: Vec::new(),
        }
    }
}

impl Default for GroundTextures {
    fn default() -> Self {
        Self {
            heightmap_texture: None,
            blend_texture: None,
            detail_textures: Vec::new(),
            quilt: None,
            ground_resources: None,
            quilt_stale: true,
            use_3way_terrain_blends: 1,
            extra_blend_tile_positions: Vec::new(),
            stable_texture_ids_cache: None,
        }
    }
}

impl Default for TerrainOverlays {
    fn default() -> Self {
        Self {
            shroud_gpu: ShroudGpuState::default(),
            ground_memory_gpu: GroundMemoryGpuState::default(),
            projected_shadow_gpu: None,
            overlay_gpu_meshes_dirty: true,
            overlay: OverlayGpuState::default(),
        }
    }
}

impl Default for TreeRendering {
    fn default() -> Self {
        Self {
            meadow: None,
            grass_enabled: true,
            tree_pipeline: None,
            tree_decal_texture_requested: false,
            tree_buffer: W3DTreeBuffer::new(),
            grove: Default::default(),
            last_tree_gpu_vertices: Vec::new(),
            tree_meshes: Vec::new(),
            tree_atlas_texture: None,
            tree_atlas_bind_group_layout: None,
            tree_atlas_sampler: None,
            tree_atlas_bind_group: None,
            tree_sway_uniform_buffer: None,
            tree_sway_bind_group: None,
        }
    }
}

impl Default for ScorchRendering {
    fn default() -> Self {
        Self {
            pipeline: None,
            texture_search_exhausted: false,
            meshes: Vec::new(),
            scorches: TerrainScorchBuffer::new(),
            texture: None,
            sampler: None,
            texture_bind_group: None,
            texture_name: String::new(),
            texture_is_fallback: false,
        }
    }
}

impl Default for SnowRendering {
    fn default() -> Self {
        Self {
            pipeline: None,
            texture_search_exhausted: false,
            mesh: SnowMesh::default(),
            texture: None,
            sampler: None,
            texture_bind_group: None,
            texture_name: String::new(),
            texture_is_fallback: false,
        }
    }
}

impl Default for TerrainViewport {
    fn default() -> Self {
        Self {
            lod_setting: TerrainVisualLOD::default(),
            scene_quality: TerrainQuality::High,
            oversize_amount: 0,
            draw_width: NORMAL_DRAW_WIDTH,
            draw_area_minimum: None,
            draw_height: NORMAL_DRAW_HEIGHT,
            draw_origin_x: 0,
            draw_origin_y: 0,
            flat_lod_meshes: Vec::new(),
        }
    }
}
