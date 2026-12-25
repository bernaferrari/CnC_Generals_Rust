//! Detached receiving-map preparation, followed by same-owner GPU hydration.
use super::*;
impl RenderPipeline {
    /// Apply C++ `setTerrainTracksDetail` to this receiving pipeline's visual.
    /// The call is intentionally unconditional: Custom LOD is reapplied on
    /// every accept and clears live tread geometry even when values repeat.
    pub(crate) fn set_native_terrain_track_detail(
        &mut self,
        rules: &game_engine::common::ini::ini_game_data::TerrainTrackRules,
    ) {
        if let Some(terrain) = self.native_terrain.as_mut() {
            let current = terrain.terrain_tracks().config();
            let mut config = game_client::terrain::TerrainTracksConfig::from_rules(rules);
            // MaxTerrainTracks and MakeTrackMarks come from the receiving
            // map's GameData, not from StaticGameLOD's three edge controls.
            config.max_terrain_tracks = current.max_terrain_tracks;
            config.make_track_marks = current.make_track_marks;
            terrain.set_terrain_tracks_detail_with_config(config);
        }
    }

    /// Convert the receiving presentation's C++ terrain-light records to the
    /// Y-up values used by terrain geometry, retaining the original light order.
    pub(crate) fn static_terrain_lighting(
        env: &crate::presentation_frame::PresentationWorldEnv,
    ) -> Option<game_client::terrain::chunk::TerrainStaticLighting> {
        let primary = env.terrain_global_lights[0]?;
        let ambient = primary.ambient;
        let scorch_diffuse = primary.diffuse;
        let lights = env
            .terrain_global_lights
            .iter()
            .flatten()
            .filter(|light| light.object_light_active)
            .map(|light| (Vec3::from_array(light.render_light_pos()), light.diffuse))
            .collect();
        Some(game_client::terrain::chunk::TerrainStaticLighting {
            lights,
            ambient,
            scorch_diffuse,
        })
    }

    pub(crate) fn prepare_native_terrain_cpu(
        env: &crate::presentation_frame::PresentationWorldEnv,
    ) -> Result<Option<game_client::terrain::terrain_visual::TerrainVisualImpl>> {
        let prepare_started = Instant::now();
        let Some(frozen) = env.runtime_heightmap.as_ref().filter(|map| map.is_usable()) else {
            return Ok(None);
        };
        let bounds = env.world_bounds_vec3();
        let world_size = (
            (bounds.1.x - bounds.0.x).abs().max(1.0),
            (bounds.1.z - bounds.0.z).abs().max(1.0),
        );
        let hint = env.heightmap_hint.as_deref().map(std::path::Path::new);
        let mut visual =
            game_client::terrain::terrain_visual::TerrainVisualImpl::new_with_track_rules(
                &env.terrain_track_rules,
            );
        visual.set_use_3way_terrain_blends(env.use_3way_terrain_blends.unwrap_or(1));
        visual.admit_water_rules(env.terrain_water_rules);
        visual.admit_road_presentation(env.terrain_roads.as_ref().clone());
        visual.set_bridge_damage(&env.bridge_damage);
        visual
            .admit_water_presentation(&env.terrain_water)
            .map_err(|error| anyhow::anyhow!("Terrain water admission failed: {error}"))?;
        visual.set_skybox_enabled(env.skybox_enabled);
        if let Some(lighting) = Self::static_terrain_lighting(env) {
            visual.admit_static_lighting(lighting);
        }
        visual.admit_terrain_definitions(
            env.terrain_definitions
                .as_ref()
                .map(Arc::clone)
                .unwrap_or_else(|| {
                    Arc::new(game_engine::common::ini::ini_terrain::TerrainTypes::new())
                }),
        );
        let heightmap_started = Instant::now();
        visual
            .load_receiving_map_heightmap(frozen.to_height_map(), hint, Some(world_size))
            .map_err(|error| anyhow::anyhow!("Terrain CPU map admission failed: {error}"))?;
        let heightmap_elapsed = heightmap_started.elapsed();
        for mark in &env.authored_scorches {
            visual.add_scorch(mark.location, mark.radius, mark.kind);
        }
        info!(
            "Native terrain CPU preparation timing: total={:.3}s heightmap_chunks={:.3}s chunks={}",
            prepare_started.elapsed().as_secs_f32(),
            heightmap_elapsed.as_secs_f32(),
            visual.debug_total_chunk_count(),
        );
        Ok(Some(visual))
    }

    /// Install only at an accepted world boundary. Later GPU preparation keeps
    /// this same CPU map, including already-admitted water and saved scorches.
    pub(crate) fn install_native_terrain_cpu(
        &mut self,
        mut visual: Option<game_client::terrain::terrain_visual::TerrainVisualImpl>,
    ) {
        if let Some(visual) = visual.as_mut() {
            visual.set_native_prop_models(true);
            if let Some(previous) = self.native_terrain.as_mut() {
                visual.inherit_ground_materials(previous);
            }
        }
        self.native_terrain = visual;
        self.flush_native_props();
        self.radar_terrain_colors = None;
        self.radar_terrain_colors_generation = self.radar_terrain_colors_generation.wrapping_add(1);
        self.heightmap_world_size = self
            .native_terrain
            .as_ref()
            .map(|visual| visual.world_size());
    }

    pub(crate) fn hydrate_native_terrain_gpu(
        &mut self,
        device: &Arc<wgpu::Device>,
        queue: &Arc<wgpu::Queue>,
    ) -> Result<bool> {
        self.hydrate_native_terrain_gpu_inner(device, queue, None)
    }

    /// Hydrate source tile bytes through the receiving application's mounted
    /// archive filesystem. The shared reader may be invoked concurrently by
    /// independent class lanes and is never retained by the render pipeline or
    /// terrain visual.
    pub(crate) fn hydrate_native_terrain_gpu_with_source_reader(
        &mut self,
        device: &Arc<wgpu::Device>,
        queue: &Arc<wgpu::Queue>,
        read_virtual_file: &(dyn Fn(&str) -> Option<Vec<u8>> + Sync),
    ) -> Result<bool> {
        self.hydrate_native_terrain_gpu_inner(device, queue, Some(read_virtual_file))
    }

    fn hydrate_native_terrain_gpu_inner(
        &mut self,
        device: &Arc<wgpu::Device>,
        queue: &Arc<wgpu::Queue>,
        read_virtual_file: Option<&(dyn Fn(&str) -> Option<Vec<u8>> + Sync)>,
    ) -> Result<bool> {
        let hydration_started = Instant::now();
        let mut init_gpu_elapsed = Duration::ZERO;
        let mut source_tiles_elapsed = Duration::ZERO;
        let mut source_tiles_loaded = 0usize;
        let mut source_tile_classes_count = 0usize;
        // Read immutable presentation inputs before taking the disjoint owner loan.
        let source_tile_classes: Vec<game_client::terrain::terrain_visual::TerrainSourceTileClass> =
            self.presentation_frame
                .as_ref()
                .into_iter()
                .flat_map(|frame| &frame.world_env.terrain_texture_classes)
                .map(
                    |class| game_client::terrain::terrain_visual::TerrainSourceTileClass {
                        first_tile: class.first_tile,
                        num_tiles: class.num_tiles,
                        width: class.width,
                        name: class.name.clone(),
                    },
                )
                .collect();
        let skybox = (self.skybox_enabled && self.has_explicit_skybox_hint())
            .then(|| self.resolved_skybox_hint());
        let explicit_skybox = self.has_explicit_skybox_hint();
        let lighting = self
            .cached_terrain_lighting
            .as_ref()
            .or(self.cached_lighting.as_ref())
            .cloned();
        let Some(visual) = self.native_terrain.as_mut() else {
            return Ok(false);
        };
        // init_gpu_resources drops skybox/bind groups; only run once per CPU map.
        if !visual.debug_gpu_resources_ready() {
            let init_started = Instant::now();
            visual
                .init_gpu_resources(device.clone(), queue.clone())
                .map_err(|error| anyhow::anyhow!("Terrain GPU hydration failed: {error}"))?;
            init_gpu_elapsed = init_started.elapsed();
        }
        if let (Some(frame), Some(read)) = (self.presentation_frame.as_ref(), read_virtual_file) {
            visual.set_bridge_damage(&frame.world_env.bridge_damage);
            visual.hydrate_bridge_models(
                frame.world_env.bridge_segments.iter().map(|span| span.template_name.as_str()),
                read,
            );
        }
        source_tile_classes_count = source_tile_classes.len();
        if !source_tile_classes.is_empty() {
            // Disk-only hydrate must not replace real BIG-backed tiles with
            // grey stand-ins (execute's late GPU path previously had no reader).
            let keep_real = read_virtual_file.is_none() && visual.has_real_source_tiles();
            if !keep_real {
                let source_started = Instant::now();
                let source_load = if let Some(read_virtual_file) = read_virtual_file {
                    visual.load_source_tiles_from_texture_classes_with_reader(
                        &source_tile_classes,
                        read_virtual_file,
                    )
                } else {
                    visual.load_source_tiles_from_texture_classes(&source_tile_classes)
                };
                source_tiles_elapsed = source_started.elapsed();
                match source_load {
                    Ok(loaded) => {
                        source_tiles_loaded = loaded;
                        debug!("Loaded {loaded} source tiles for receiving terrain");
                    }
                    Err(error) => warn!("Terrain source tile load failed: {error}"),
                }
            }
        }
        if let Some(textures) = skybox {
            let borrowed = [
                textures[0].as_str(),
                textures[1].as_str(),
                textures[2].as_str(),
                textures[3].as_str(),
                textures[4].as_str(),
            ];
            if let Err(error) = visual.replace_skybox_textures(&[""; 5], &borrowed) {
                if explicit_skybox {
                    warn!("Failed to apply authored skybox textures: {error}");
                } else {
                    debug!("Mounted assets omit fallback skybox: {error}");
                }
            }
        }
        if let Some(lighting) = lighting {
            visual.set_lighting(
                lighting.sun_direction,
                lighting.sun_color,
                lighting.ambient_color,
                lighting.fog_color,
                lighting.fog_range,
            );
        }
        self.radar_terrain_colors = visual.freeze_radar_terrain_colors();
        self.radar_terrain_colors_generation = self.radar_terrain_colors_generation.wrapping_add(1);
        self.heightmap_world_size = Some(visual.world_size());
        self.pending_heightmap_hint_load = false;
        info!(
            "Native terrain hydration timing: total={:.3}s init_gpu={:.3}s source_tiles={:.3}s classes={} tiles={}",
            hydration_started.elapsed().as_secs_f32(),
            init_gpu_elapsed.as_secs_f32(),
            source_tiles_elapsed.as_secs_f32(),
            source_tile_classes_count,
            source_tiles_loaded,
        );
        Ok(true)
    }
}

#[cfg(test)]
#[path = "native_terrain_cpu_tests.rs"]
mod tests;
