//! Per-map template overrides, companion INIs and terrain construction.
use super::*;

impl GameLogic {
    pub(super) fn reset_map_contents(&mut self, request: &MapRequest<'_>) -> Result<(), String> {
        let map_name = request.map_name;
        let definition_source = request.definition_source;
        let campaign_context = &request.campaign;
        // A failed decode must never leave the previous map marked playable.
        // `load_map_with_progress` mutates the world incrementally, so the
        // successful tail below is the only place allowed to set this back to
        // true. This matters especially for a selected-map → default-map
        // fallback: if both attempts fail, callers must see that no map loaded.
        self.scenario.map_load.map_loaded = false;
        self.finish_all_building_sounds();
        self.objects
            .retire_owned_scalar_stamps(&mut self.partition_manager);
        self.objects.clear();
        // A newly admitted map must not inherit reservations or requests
        // belonging to the objects retired above.
        self.pathfinding_system.reset_for_new_timeline();
        self.roster.ai_groups.clear_groups();
        self.view.draw_effects.host_ghost_draws.clear();
        self.partition_manager =
            crate::game_logic::partition_manager::PartitionManager::with_scalar_owner(
                self.services.world_services.shroud(),
            );
        self.partition_manager
            .set_map_extent(self.battle.bounds.world_min, self.battle.bounds.world_max);
        crate::lock_or_recover(self.services.world_services.shroud()).reset_for_new_game();
        self.view
            .session_view
            .camera
            .movement_policy
            .clear_map_rules();
        self.mission.beacons.beacon_client.clear();
        self.restore_map_definitions()?;
        self.scenario.scripting.named_script_cache.clear();
        self.feedback.construction_events.reset();
        self.scenario.map_load.map_name = map_name.to_string();
        self.scenario.map_load.map_definition_source =
            Some(definition_source.unwrap_or(map_name).to_string());
        // A new map must not inherit the preceding map's raw flight surface.
        self.battle.terrain = None;
        self.battle.environment.atmosphere = Default::default();
        self.battle.environment.ground_surface = None;
        self.battle.environment.landscape = Default::default();
        self.view
            .terrain_visuals
            .runtime_terrain_texture_classes
            .clear();
        self.configure_victory_rules_for_map(map_name, campaign_context);
        self.reset_map_script_state();
        self.scenario.objectives.mission_objectives =
            self.load_campaign_objectives(campaign_context);
        self.rebuild_objective_lookup();
        Ok(())
    }

    /// Apply Map.ini then Solo.ini to each catalog in dependency order.
    fn apply_map_companions(&mut self, sources: &[String]) -> Result<(), String> {
        let mut damage_fx = self.rules.combat_rules.damage_fx_base.clone();
        for source in sources {
            damage_fx.apply_source(source).map_err(|error| {
                format!("Cannot admit receiving map DamageFX definitions: {error}")
            })?;
        }
        self.rules.combat_rules.damage_fx_definitions = damage_fx;
        self.admit_locomotor_companion_sources(sources)
            .map_err(|error| format!("Cannot admit receiving map locomotors: {error}"))?;
        if !sources.is_empty()
            && let Some(base) = &self.definitions.player_setup.player_template_definitions
        {
            let mut candidate = base.clone();
            for source in sources {
                candidate.apply_companion_source(source).map_err(|error| {
                    format!("Cannot admit receiving map PlayerTemplate rules: {error}")
                })?;
            }
            self.definitions.player_setup.player_template_definitions = Some(candidate);
        }
        self.admit_body_damage_companion_sources(sources)
            .map_err(|error| format!("Cannot admit receiving map Body rules: {error}"))?;
        self.admit_tunnel_capacity_companion_sources(sources)
            .map_err(|error| format!("Cannot admit receiving map tunnel capacity: {error}"))?;
        self.admit_combat_bonus_companion_sources(sources)
            .map_err(|error| format!("Cannot admit receiving map combat bonuses: {error}"))?;
        self.admit_lighting_companion_sources(sources)
            .map_err(|error| format!("Cannot admit receiving map lighting rules: {error}"))?;
        self.apply_receiving_module_overrides(sources)
            .map_err(|error| format!("Cannot admit receiving map Object modules: {error}"))?;
        self.apply_camera_input_overrides(sources)
            .map_err(|error| {
                format!("Cannot admit receiving map camera input overrides: {error}")
            })?;
        self.apply_camera_movement_overrides(sources)
            .map_err(|error| format!("Cannot admit receiving map camera movement rule: {error}"))?;
        self.apply_receiving_ocl_overrides(sources)
            .map_err(|error| format!("Cannot admit receiving map OCL overrides: {error}"))?;
        self.apply_receiving_weapon_overrides(sources)
            .map_err(|error| format!("Cannot admit map weapon overrides: {error}"))?;
        #[cfg(feature = "game_client")]
        self.admit_fx_companion_sources(sources)
            .map_err(|error| format!("Cannot admit receiving map FX definitions: {error}"))?;
        Ok(())
    }

    fn map_definition_baseline(&self) -> MapMetadata {
        MapMetadata {
            upgrade_definitions: Some(
                self.definitions
                    .map_definitions
                    .upgrade_definition_base
                    .clone(),
            ),
            terrain_definitions: Some(Arc::clone(self.effective_terrain_definitions())),
            road_definitions: Some(self.terrain_road_baseline().clone()),
            armor_definitions: self.current_armor_definitions().cloned(),
            camera_clip_rules: Some(self.view.session_view.camera.clip_policy.current()),
            camera_shake_rules: Some(self.view.session_view.camera.shake_policy.current()),
            camera_rules: Some(self.view.session_view.camera.settings.current()),
            production_energy: Some(*self.production_energy_rules()),
            power_bar_rules: Some(self.power_bar_baseline()),
            body_auto_particle_rules: Some(
                self.weapons
                    .combat_particles
                    .body_auto_particle_baseline()
                    .clone(),
            ),
            physics_rules: Some(self.rules.combat_rules.physics_definitions.effective),
            ..Default::default()
        }
    }

    #[cfg(feature = "game_client")]
    pub(super) fn load_external_heightmap(
        &mut self,
        native: &mut Option<&mut dyn NativeMapAdmission>,
    ) -> Result<(), String> {
        use crate::game_logic::pathfinding::PathfindingGround;
        use game_client::terrain::height_map::HeightMap;
        let Some(path) = self.heightmap_hint() else {
            return Ok(());
        };
        let Some(name) = path.to_str() else {
            return Ok(());
        };
        let loaded = match path.extension().and_then(|ext| ext.to_str()) {
            Some("hmp") => HeightMap::load_hmp(name),
            Some("tga") => HeightMap::load_tga(name),
            Some("raw") => HeightMap::load_raw(name),
            _ => {
                log::warn!("Unsupported heightmap '{name}'");
                return Ok(());
            }
        };
        let mut heightmap = match loaded {
            Ok(map) => map,
            Err(error) => {
                log::warn!("Failed to load heightmap '{name}': {error}");
                return Ok(());
            }
        };
        let border_size = heightmap.border_size;
        apply_cpp_heightmap_xy_and_border(&mut heightmap, border_size);
        let border = heightmap.border_size.max(0) as u32;
        self.battle.terrain = Some(super::super::terrain::TerrainData::from_heightmap(
            heightmap,
            self.battle.bounds.world_min,
            self.battle.bounds.world_max,
            border,
        ));
        if self.scenario.map_load.last_map_settings.is_some() {
            let mut effects = map_effects(native);
            self.ground_loaded_map_objects_to_terrain(&mut effects);
        }
        self.seed_pathfinding_from_terrain_with_effects_checked(&mut map_effects(native))
            .map_err(|error| error.to_string())?;
        let wall_height = self.pathfind_ai_rules().wall_height;
        let ground = crate::read_or_recover(self.services.world_services.terrain());
        let source = if self.scenario.map_load.map_loaded || ground.has_height_map() {
            PathfindingGround::receiving(ground.geometry())
        } else {
            PathfindingGround::mapless(self.battle.terrain.as_ref(), &self.pathfinding_system.grid)
        };
        self.pathfinding_system.apply_structure_static_blocks(
            self.objects
                .read()
                .with_players(&self.roster.players)
                .with_team_factory(&self.team_factory),
            wall_height,
            &source,
        );
        Ok(())
    }

    /// Keep the resolved definition source beside the decoded geometry.
    /// Map rejection stays distinct from a progress callback failure.
    pub(super) fn read_and_admit_map_settings(
        &mut self,
        request: &MapRequest<'_>,
        chunky: &ChunkyMap,
        application_assets: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<Option<Arc<InstalledMapSettings>>, String> {
        let map_name = request.map_name;
        let definition_source = request.definition_source;
        log::info!(
            "Resolved map '{}' to '{}'",
            map_name,
            chunky.source.display()
        );
        // An ordinary bare/virtual name must retain the directory
        // actually resolved by this decode for future saved companions.
        // Saved pristine identities remain explicit, independent from
        // the extracted ChunkyMap geometry source.
        let definition_source = definition_source.map_or_else(
            || chunky.source.to_string_lossy().into_owned(),
            str::to_string,
        );
        self.scenario.map_load.map_definition_source = Some(definition_source.clone());
        let Some(companion_sources) =
            self.admit_definition_companions(&definition_source, application_assets)
        else {
            return Ok(None);
        };
        if log::log_enabled!(log::Level::Debug)
            && let Some(chunks) =
                super::super::script_loader::inspect_map_chunks_from_chunky(chunky)
        {
            log::debug!(
                "Map '{}' contains chunky sections: {}",
                map_name,
                chunks.join(", ")
            );
        }
        self.map_progress(report_progress, 0.34, "Parsing map chunks")?;
        log::info!(
            "Map '{}' parsed: {} TOC entries, body offset {} bytes",
            map_name,
            chunky.toc.len(),
            chunky.body_offset
        );
        let settings_started = Instant::now();
        self.map_progress(report_progress, 0.36, "Reading map settings")?;
        let Some(meta) = self.parse_map_definitions(
            map_name,
            &definition_source,
            chunky,
            &companion_sources,
            application_assets,
        ) else {
            return Ok(None);
        };
        let settings = Arc::new(InstalledMapSettings::new(meta));
        log::info!(
            "Map '{}' settings parse finished in {:.2}s (present=true)",
            map_name,
            settings_started.elapsed().as_secs_f32(),
        );
        Ok(Some(settings))
    }

    fn apply_authored_map_settings(&mut self, map_name: &str, meta: &mut MapMetadata) -> bool {
        let shell_beach = self.rules.match_rules.game_mode == GameMode::Shell
            && map_name
                .replace('\\', "/")
                .eq_ignore_ascii_case("Maps/ShellMapMD/ShellMapMD.map");
        // Map XY becomes host XZ, reversing rotation about up.
        // Both spellings occur in the stock modular pier set.
        for prop in &mut meta.objects {
            let dock = prop.template.get(..9).is_some_and(|prefix| {
                prefix.eq_ignore_ascii_case("DockPiece") || prefix.eq_ignore_ascii_case("DockPeice")
            });
            if dock
                || (shell_beach
                    && prop
                        .template
                        .eq_ignore_ascii_case("AmericaVehicleBattleShip"))
            {
                prop.rotation = prop.rotation.map(|angle| -angle);
            } else if shell_beach && prop.template.starts_with("RocksG") && prop.position.z < 0.0 {
                // The offshore clusters have a flat mesh base.
                // Seat the lower skirt beneath the waterline.
                prop.position.z *= 2.0;
            }
        }
        if let Some(lighting) = &meta.lighting {
            self.apply_map_lighting(lighting);
        }
        if let Some(definitions) = &meta.upgrade_definitions {
            self.definitions.map_definitions.upgrade_definitions = definitions.clone();
        }
        if let Some(definitions) = &meta.armor_definitions {
            self.admit_armor_definitions(Arc::clone(definitions));
        }
        if let Some(definitions) = &meta.terrain_definitions {
            self.definitions.map_definitions.terrain_definitions = Arc::clone(definitions);
        }
        if let Some(definitions) = &meta.road_definitions {
            self.definitions
                .map_definitions
                .terrain_road_definitions
                .install_map(definitions.clone());
        }
        self.scenario.map_load.weather_definition_updates = meta.weather_definition_updates.clone();
        if let Some(rules) = meta.camera_shake_rules
            && let Err(error) = self.admit_camera_map_shake(rules)
        {
            log::warn!("Map camera shake admission failed: {error}");
            return false;
        }
        if let Some(rules) = meta.camera_clip_rules {
            self.admit_camera_map_clip(rules);
        }
        if let Some(rules) = meta.camera_rules
            && let Err(error) = self.admit_camera_map_rules(rules)
        {
            log::warn!("Map camera rules admission failed: {error}");
            return false;
        }
        if let Some(rules) = meta.physics_rules
            && let Err(error) = self.admit_physics_map_rules(rules)
        {
            log::warn!("Map Physics admission failed: {error}");
            return false;
        }
        if let Some(rules) = meta.production_energy {
            self.definitions.map_definitions.production_energy.effective = rules;
        }
        if let Some(rules) = meta.power_bar_rules {
            self.definitions
                .map_definitions
                .power_bar_definitions
                .effective = rules;
        }
        if let Some(rules) = &meta.body_auto_particle_rules {
            self.weapons
                .combat_particles
                .apply_body_auto_particle_map_rules(rules.clone());
        }
        true
    }

    /// Terrain admission supplies bounds and the height data. Keep all bridge
    /// and movement claims when the receiving path grid changes dimensions.
    pub(super) fn prepare_authored_map_grid(
        &mut self,
        metadata: &MapMetadata,
        authored_terrain: super::super::world_players::AuthoredTerrainAdmission,
    ) -> bool {
        let terrain_owner = Arc::clone(self.services.world_services.terrain());
        let heightmap_dimensions = authored_terrain.has_height_map.then(|| {
            let terrain = crate::read_or_recover(&terrain_owner);
            let heights = terrain.height_map();
            let (width, height) = heights.extents();
            (width, height, heights.border_size())
        });
        let blend_tile_data = authored_terrain.blend_tiles;

        self.install_authored_map_bounds(metadata, heightmap_dimensions);
        if let Err(error) = self.initialize_receiving_partition_grid() {
            log::error!("Cannot initialize receiving partition grid: {error}");
            return false;
        }
        // Boundaries are already checked and installed by terrain admission.
        // Keep one resident grid spanning every usable script boundary.
        let bounds = &self.battle.bounds;
        let (path_width, path_height) = if authored_terrain.has_height_map {
            let terrain = crate::read_or_recover(&terrain_owner);
            let extent = terrain.geometry().maximum_pathfind_extent();
            (
                bounds.world_width.max(extent.hi.x - extent.lo.x),
                bounds.world_height.max(extent.hi.y - extent.lo.y),
            )
        } else {
            (bounds.world_width, bounds.world_height)
        };
        let mut pathfinding = PathfindingSystem::new_with_origin(
            self.battle.bounds.world_min,
            path_width,
            path_height,
        );
        pathfinding
            .grid
            .inherit_bridge_admission(&mut self.pathfinding_system.grid);
        pathfinding
            .grid
            .inherit_goal_ownership(&self.pathfinding_system.grid);
        self.pathfinding_system = pathfinding;
        self.refresh_pathfinding_ai_definitions();

        if let Some(dimensions) = heightmap_dimensions {
            if self.rules.motion_rules.enhanced()
                && let Some(tiles) = blend_tile_data.as_ref()
            {
                self.battle.environment.ground_surface =
                    super::super::ground_surface::GroundSurface::from_map(
                        dimensions,
                        tiles,
                        &self.view.terrain_visuals.runtime_road_segments,
                    );
            }
            self.battle.terrain = Some(super::super::terrain::TerrainData::from_authored_map(
                dimensions,
                self.battle.bounds.world_min,
                self.battle.bounds.world_max,
                blend_tile_data,
                self.effective_terrain_definitions(),
            ));
        }
        if self.battle.terrain.is_some() {
            let terrain_owner = self.services.world_services.terrain().clone();
            let terrain = crate::read_or_recover(&terrain_owner);
            self.reclassify_pathfinding_from_terrain(terrain.geometry(), terrain.regions());
        }
        self.pathfinding_system.map_ready = true;
        true
    }

    fn restore_map_definitions(&mut self) -> Result<(), String> {
        if self
            .definitions
            .object_content
            .receiving_module_content
            .is_some()
            && self
                .definitions
                .object_content
                .receiving_map_overrides_applied
        {
            if let Some(crate::game_logic::game_logic::host::ReceivingTemplateBaseline::Snapshot(
                baseline,
            )) = &self.definitions.object_content.receiving_template_baseline
            {
                self.definitions.templates = (**baseline).clone();
                self.invalidate_build_facility_template_names_cache();
            }
            // Direct map admission also enters without the broader engine reset.
            // Restore original base versions before ordered Map/Solo declarations.
            if let Some(content) = self
                .definitions
                .object_content
                .receiving_module_content
                .as_mut()
            {
                content.reset_map_overrides();
            }
            if let Some(definitions) = self
                .definitions
                .object_content
                .receiving_object_definitions
                .as_mut()
            {
                definitions.reset_map_overrides();
            }
            self.refresh_receiving_client_templates();
            self.definitions
                .object_content
                .receiving_map_overrides_applied = false;
        }
        self.rules.combat_rules.physics_definitions.effective =
            self.rules.combat_rules.physics_definitions.base;
        self.definitions
            .map_definitions
            .production_energy
            .effective
            .value_per_supply_box = self
            .definitions
            .map_definitions
            .production_energy
            .base
            .value_per_supply_box;
        self.rules
            .combat_rules
            .locomotor_definitions
            .set_admitted(self.rules.combat_rules.locomotor_definition_base.clone());
        self.restore_projectile_definition_base()
            .map_err(|error| format!("Cannot restore receiving projectile base: {error}"))?;
        self.rules.combat_rules.body_damage_definitions.effective =
            self.rules.combat_rules.body_damage_definitions.base;
        self.weapons
            .combat_particles
            .reset_body_auto_particle_map_rules();
        self.restore_combat_bonus_baseline();
        self.restore_tunnel_capacity_baseline();
        self.rules.combat_rules.lighting_definitions.effective =
            self.rules.combat_rules.lighting_definitions.base.clone();
        self.definitions
            .map_definitions
            .terrain_road_definitions
            .reset_map();
        self.reset_ocl_map_definitions();
        Ok(())
    }

    fn admit_definition_companions(
        &mut self,
        definition_source: &str,
        application_assets: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
    ) -> Option<Vec<(std::path::PathBuf, String)>> {
        let companions = if let Some(assets) = application_assets {
            let mut assets = crate::lock_or_recover(assets);
            super::super::script_loader::read_owned_definition_companions(
                assets.archive_file_system_mut(),
                definition_source,
            )
        } else if self
            .definitions
            .object_content
            .receiving_module_content
            .is_some()
        {
            super::super::script_loader::read_receiving_definition_companions(definition_source)
        } else {
            Ok(super::super::script_loader::read_weapon_override_companions(definition_source))
        };
        let companion_sources = match companions {
            Ok(sources) => sources,
            Err(error) => {
                log::error!("Cannot read receiving map definitions: {error}");
                return None;
            }
        };
        // Catalogs consume a slice of texts. Keep paths beside them for the
        // settings parser without cloning the contents of either INI.
        let (paths, sources): (Vec<_>, Vec<_>) = companion_sources.into_iter().unzip();
        if let Err(error) = self.apply_map_companions(&sources) {
            log::error!("{error}");
            return None;
        }
        Some(paths.into_iter().zip(sources).collect())
    }

    fn reset_map_script_state(&mut self) {
        self.scenario.scripts_loaded = false;
        self.scenario
            .scripting
            .script_event_pump_in_flight
            .store(false, Ordering::Release);
        self.scenario.scripting.loaded_script_lists.clear();
        // The admission retains actual interpreter difficulty even across a
        // failed selected-map attempt. C++ reset/newMap do not reset it.
        // Keep the reset receiving interpreter installed through decode errors.
        // Successful script-definition admission replaces it at its existing phase.
        self.set_script_input_enabled(true);
        self.scenario.scripting.script_broadcasts.clear();
        self.scenario.scripting.new_script_messages.clear();
        self.mission.script_view.pending_popup_messages.clear();
        self.mission.script_view.pending_view_guardband = None;
        self.mission.script_view.native_view_guardband = [0.; 2];
        self.mission.script_view.pending_camera_bw_mode = None;
        self.mission.script_view.pending_camera_motion_blur.clear();
        self.mission.script_hud.script_skybox_enabled = true;
        self.mission.script_hud.script_cameo_flash_count.clear();
        self.mission.script_hud.script_named_timers.clear();
        self.mission.script_hud.script_named_timer_display_shown = true;
        self.mission.script_hud.script_superweapon_display_enabled = true;
        self.mission
            .script_hud
            .script_superweapon_hidden_objects
            .clear();
        self.mission
            .script_hud
            .eva_superweapon_science_hidden
            .clear();
    }

    fn parse_map_definitions(
        &mut self,
        map_name: &str,
        definition_source: &str,
        chunky: &ChunkyMap,
        companion_sources: &[(std::path::PathBuf, String)],
        application_assets: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
    ) -> Option<MapMetadata> {
        let mut ai_draft = self
            .definitions
            .map_definitions
            .ai_definitions
            .map_override_draft();
        let mut asset_guard = application_assets.map(crate::lock_or_recover);
        let parsed = super::super::script_loader::parse_map_settings_from_loaded_chunky(
            definition_source,
            chunky,
            self.map_definition_baseline(),
            Some(&mut ai_draft),
            Some(
                self.definitions
                    .object_content
                    .receiving_module_content
                    .as_ref()
                    .map(|content| content.science_facts())
                    .unwrap_or_default(),
            ),
            (application_assets.is_some()
                || self
                    .definitions
                    .object_content
                    .receiving_module_content
                    .is_some())
            .then_some(companion_sources),
            self.definitions
                .player_setup
                .player_template_definitions
                .is_some(),
            self.rules.combat_rules.locomotor_definition_base.is_some(),
            asset_guard
                .as_mut()
                .map(|assets| assets.archive_file_system_mut()),
        );
        drop(asset_guard);
        let mut meta = match parsed {
            Ok(meta) => meta,
            Err(error) => {
                log::warn!("Map settings parse failed: {error}");
                return None;
            }
        };
        if let Err(error) = self.admit_ai_map_overrides(ai_draft) {
            log::warn!("Map AI definition admission failed: {error}");
            return None;
        }
        if !self.apply_authored_map_settings(map_name, &mut meta) {
            return None;
        }
        Some(meta)
    }

    fn install_authored_map_bounds(
        &mut self,
        metadata: &MapMetadata,
        heightmap_dimensions: Option<(i32, i32, i32)>,
    ) {
        let bounds = &mut self.battle.bounds;
        if let Some((min, max)) = super::super::script_loader::resolved_map_height_bounds(
            Some(metadata),
            heightmap_dimensions,
        ) {
            bounds.world_min = min;
            bounds.world_max = max;
            bounds.world_width = (max.x - min.x).max(1.0);
            bounds.world_height = (max.z - min.z).max(1.0);
        } else {
            let x = bounds.world_width * 0.5;
            let z = bounds.world_height * 0.5;
            bounds.world_min = Vec3::new(-x, 0.0, -z);
            bounds.world_max = Vec3::new(x, 0.0, z);
        }
    }
}
