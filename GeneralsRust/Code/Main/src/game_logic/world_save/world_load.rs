//! Map loading, validation helpers, and load side effects.
#![allow(unused_imports, non_snake_case)]
use super::*;
use super::script_loader::{ChunkyMap, InstalledMapSettings, MapMetadata, PlacedObject};

type MapProgress<'a> = dyn FnMut(
    &mut game_engine::common::random_value::RandomState,
    &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    f32,
    &str,
) -> Result<(), String> + 'a;

impl GameLogic {

    /// Install the one-shot worker decode for the next requested map load.
    /// The preload is input, not a cache: the matching attempt consumes it and
    /// any mismatched attempt drops it instead of reusing stale bytes.
    pub(crate) fn install_owned_chunky_map_preload(
        &mut self,
        map_name: &str,
        preload: crate::game_logic::script_loader::OwnedChunkyMapPreload,
    ) {
        self.scenario.map_load.preloaded_owned_chunky_map = Some((map_name.to_owned(), preload));
    }

    fn take_owned_chunky_map_preload(
        &mut self,
        map_name: &str,
    ) -> Option<crate::game_logic::script_loader::OwnedChunkyMapPreload> {
        let (expected, preload) = self.scenario.map_load.preloaded_owned_chunky_map.take()?;
        (expected == map_name).then_some(preload)
    }

    fn is_optimized_map_tree(&self, template: &str) -> bool {
        self.definitions.templates
            .get(template)
            .is_some_and(ThingTemplate::is_optimized_map_tree)
    }

    fn is_map_shrubbery(&self, template: &str) -> bool {
        self.definitions.templates
            .get(template)
            .is_some_and(ThingTemplate::is_map_shrubbery)
    }

    fn should_skip_map_shrubbery(
        &self,
        template: &str,
        use_trees: bool,
        recorder_is_multiplayer: bool,
    ) -> bool {
        self.is_map_shrubbery(template)
            && !super::super::lighting_rules::map_object_allowed_by_tree_lod(
                true,
                use_trees,
                recorder_is_multiplayer,
            )
    }

    /// Replay commands belong to their recorded map; never substitute another match.
    #[cfg(test)]
    pub(crate) fn load_recorded_map_with_progress<F>(
        &mut self,
        map: &str,
        progress: F,
    ) -> Option<String>
    where
        F: FnMut(f32, &str),
    {
        self.load_map_with_progress(map, progress)
            .then(|| map.to_owned())
    }

    #[cfg(feature = "game_client")]
    fn ground_loaded_map_objects_to_terrain(&mut self, effects: &mut ScriptPresentationEffects<'_>) {
        let Some(settings) = self.scenario.map_load.last_map_settings.as_ref() else {
            return;
        };
        // Sample the entire placement list before moving any object or firing effects.
        let grounded: Vec<_> = self.scenario.map_load.spawned_map_object_ids.iter().map(|&(id, index)| {
            let pos = &settings.metadata.objects[index].position;
            let mut at = Vec3::new(pos.x, 0.0, pos.y);
            at.y = pos.z + self.terrain_ground_height_at(at).unwrap_or(0.0);
            (id, at)
        }).collect();
        let frame = self.timing.frame;
        for (id, at) in grounded {
            if self.set_owned_object_position_with_effects(id, at, frame, effects)
                && let Some(object) = self.objects.get_mut(&id)
            {
                object.set_ground_height_residual(at.y, true);
            }
        }
    }

    /// Load a map with optional milestone progress reporting.
    pub fn load_map_with_progress<F>(&mut self, map_name: &str, report_progress: F) -> bool
    where
        F: FnMut(f32, &str),
    {
        let difficulty = self.script_interpreter().map(|runtime| runtime.frame().difficulty);
        self.load_map_with_script_difficulty_and_progress(map_name, difficulty, report_progress)
    }

    fn load_map_with_script_difficulty_and_progress<F>(
        &mut self,
        map_name: &str,
        difficulty: Option<generals_game_domain::AIDifficulty>,
        report_progress: F,
    ) -> bool
    where
        F: FnMut(f32, &str),
    {
        self.with_own_services_mut(|this| {
            this.load_map_with_definition_source_and_progress(
                map_name,
                None,
                difficulty,
                None,
                None,
                crate::save_load::CampaignMapContext::default(),
                report_progress,
            )
        })
    }

    #[cfg(test)]
    pub(crate) fn load_map_with_progress_and_native<F>(
        &mut self,
        map_name: &str,
        mut progress: F,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> bool
    where
        F: FnMut(f32, &str),
    {
        self.load_map_with_progress_and_native_checked(
            map_name,
            |_, _audio_policy, value, phase| {
                progress(value, phase);
                Ok(())
            },
            native,
        )
        .unwrap_or_else(|error| {
            log::error!("Map admission failed: {error}");
            false
        })
    }

    pub(crate) fn load_map_with_progress_and_native_checked<F>(
        &mut self,
        map_name: &str,
        progress: F,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<bool, String>
    where
        F: FnMut(
            &mut game_engine::common::random_value::RandomState,
            &game_engine::common::audio::script_policy::ScriptAudioPolicy,
            f32,
            &str,
        ) -> Result<(), String>,
    {
        self.load_map_with_campaign_context_and_progress_and_native_checked(
            map_name,
            crate::save_load::CampaignMapContext::default(),
            progress,
            native,
        )
    }

    pub(crate) fn load_map_with_campaign_context_and_progress_and_native_checked<F>(
        &mut self,
        map_name: &str,
        campaign_context: crate::save_load::CampaignMapContext,
        progress: F,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<bool, String>
    where
        F: FnMut(
            &mut game_engine::common::random_value::RandomState,
            &game_engine::common::audio::script_policy::ScriptAudioPolicy,
            f32,
            &str,
        ) -> Result<(), String>,
    {
        let difficulty = self.script_interpreter().map(|runtime| runtime.frame().difficulty);
        self.load_map_with_script_difficulty_and_native_checked(
            map_name,
            difficulty,
            campaign_context,
            progress,
            native,
        )
    }

    fn load_map_with_script_difficulty_and_native_checked<F>(
        &mut self,
        map_name: &str,
        difficulty: Option<generals_game_domain::AIDifficulty>,
        campaign_context: crate::save_load::CampaignMapContext,
        progress: F,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<bool, String>
    where
        F: FnMut(
            &mut game_engine::common::random_value::RandomState,
            &game_engine::common::audio::script_policy::ScriptAudioPolicy,
            f32,
            &str,
        ) -> Result<(), String>,
    {
        self.with_own_services_mut(|this| {
            this.load_map_with_definition_source_and_progress_checked(
                map_name,
                None,
                difficulty,
                None,
                native,
                campaign_context,
                progress,
            )
        })
    }

    /// Saved geometry stays on the extracted map; only companion INIs use the
    /// original source, as in C++ GameLogic::loadMapINI saved-directory branch.
    #[cfg(test)]
    pub(crate) fn load_map_with_definition_source(&mut self, map_name: &str, source: &str) -> bool {
        self.load_map_with_definition_source_and_water_delivery(map_name, source, None)
    }

    #[cfg(test)]
    pub(crate) fn load_map_with_definition_source_and_water_delivery(
        &mut self,
        map_name: &str,
        source: &str,
        water_delivery: Option<&mut dyn FnMut(&generals_sim::terrain::WaterGridState)>,
    ) -> bool {
        self.load_map_with_definition_source_and_water_delivery_and_native(
            map_name,
            source,
            water_delivery,
            None,
        )
    }

    #[cfg(test)]
    pub(crate) fn load_map_with_definition_source_and_water_delivery_and_native(
        &mut self,
        map_name: &str,
        source: &str,
        water_delivery: Option<&mut dyn FnMut(&generals_sim::terrain::WaterGridState)>,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> bool {
        self.load_map_with_definition_source_and_water_delivery_and_native_checked(
            map_name,
            source,
            water_delivery,
            native,
        )
        .unwrap_or_else(|error| {
            log::error!("Map admission failed: {error}");
            false
        })
    }

    #[cfg(test)]
    pub(crate) fn load_map_with_definition_source_and_water_delivery_and_native_checked(
        &mut self,
        map_name: &str,
        source: &str,
        water_delivery: Option<&mut dyn FnMut(&generals_sim::terrain::WaterGridState)>,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<bool, String> {
        self.load_map_with_campaign_context_and_definition_source_and_water_delivery_and_native_checked(
            map_name,
            source,
            crate::save_load::CampaignMapContext::default(),
            water_delivery,
            native,
        )
    }

    pub(crate) fn load_map_with_campaign_context_and_definition_source_and_water_delivery_and_native_checked(
        &mut self,
        map_name: &str,
        source: &str,
        campaign_context: crate::save_load::CampaignMapContext,
        water_delivery: Option<&mut dyn FnMut(&generals_sim::terrain::WaterGridState)>,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<bool, String> {
        let difficulty = self.script_interpreter().map(|runtime| runtime.frame().difficulty);
        self.with_own_services_mut(|this| {
            this.load_map_with_definition_source_and_progress_checked(
                map_name,
                Some(source),
                difficulty,
                water_delivery,
                native,
                campaign_context,
                |_, _, _, _| Ok(()),
            )
        })
    }

    fn reset_map_contents(
        &mut self,
        map_name: &str,
        definition_source: Option<&str>,
        campaign_context: &crate::save_load::CampaignMapContext,
    ) -> Result<(), String> {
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
        crate::lock_or_recover(self.services.world_services.shroud())
            .reset_for_new_game();
        self.view.session_view.camera.movement_policy.clear_map_rules();
        self.mission.beacons.beacon_client.clear();
        if self.definitions.object_content.receiving_module_content.is_some() && self.definitions.object_content.receiving_map_overrides_applied {
            if let Some(crate::game_logic::game_logic::host::ReceivingTemplateBaseline::Snapshot(
                baseline,
            )) = &self.definitions.object_content.receiving_template_baseline
            {
                self.definitions.templates = (**baseline).clone();
                self.invalidate_build_facility_template_names_cache();
            }
            // Direct map admission also enters without the broader engine reset.
            // Restore original base versions before ordered Map/Solo declarations.
            if let Some(content) = self.definitions.object_content.receiving_module_content.as_mut() {
                content.reset_map_overrides();
            }
            if let Some(definitions) = self.definitions.object_content.receiving_object_definitions.as_mut() {
                definitions.reset_map_overrides();
            }
            self.refresh_receiving_client_templates();
            self.definitions.object_content.receiving_map_overrides_applied = false;
        }
        self.rules.combat_rules.physics_definitions.effective = self.rules.combat_rules.physics_definitions.base;
        self.definitions.map_definitions.production_energy.effective.value_per_supply_box =
            self.definitions.map_definitions.production_energy.base.value_per_supply_box;
        self.rules.combat_rules.locomotor_definitions
            .set_admitted(self.rules.combat_rules.locomotor_definition_base.clone());
        self.restore_projectile_definition_base()
            .map_err(|error| format!("Cannot restore receiving projectile base: {error}"))?;
        self.rules.combat_rules.body_damage_definitions.effective = self.rules.combat_rules.body_damage_definitions.base;
        self.weapons.combat_particles.reset_body_auto_particle_map_rules();
        self.restore_combat_bonus_baseline();
        self.restore_tunnel_capacity_baseline();
        self.rules.combat_rules.lighting_definitions.effective = self.rules.combat_rules.lighting_definitions.base.clone();
        self.definitions.map_definitions.terrain_road_definitions.reset_map();
        self.reset_ocl_map_definitions();
        self.scenario.scripting.named_script_cache.clear();
        self.feedback.construction_events.reset();
        self.scenario.map_load.map_name = map_name.to_string();
        self.scenario.map_load.map_definition_source = Some(definition_source.unwrap_or(map_name).to_string());
        // A new map must not inherit the preceding map's raw flight surface.
        self.battle.terrain = None;
        self.battle.environment.atmosphere = Default::default();
        self.battle.environment.ground_surface = None;
        self.battle.environment.landscape = Default::default();
        self.view.terrain_visuals.runtime_terrain_texture_classes.clear();
        self.configure_victory_rules_for_map(map_name, campaign_context);
        self.scenario.scripts_loaded = false;
        self.scenario.scripting.script_event_pump_in_flight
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
        self.mission.script_hud.script_superweapon_hidden_objects.clear();
        self.mission.script_hud.eva_superweapon_science_hidden.clear();
        self.scenario.objectives.mission_objectives = self.load_campaign_objectives(campaign_context);
        self.rebuild_objective_lookup();
        Ok(())
    }

    /// Apply Map.ini then Solo.ini to each catalog in dependency order.
    fn apply_map_companions(&mut self, sources: &[String]) -> Result<(), String> {
        let mut damage_fx = self.rules.combat_rules.damage_fx_base.clone();
        for source in sources {
            damage_fx.apply_source(source)
                .map_err(|error| format!("Cannot admit receiving map DamageFX definitions: {error}"))?;
        }
        self.rules.combat_rules.damage_fx_definitions = damage_fx;
        self.admit_locomotor_companion_sources(sources)
            .map_err(|error| format!("Cannot admit receiving map locomotors: {error}"))?;
        if !sources.is_empty() && let Some(base) = &self.definitions.player_setup.player_template_definitions {
            let mut candidate = base.clone();
            for source in sources {
                candidate.apply_companion_source(source)
                    .map_err(|error| format!("Cannot admit receiving map PlayerTemplate rules: {error}"))?;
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
            .map_err(|error| format!("Cannot admit receiving map camera input overrides: {error}"))?;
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

    fn map_definition_baseline(&self) -> super::script_loader::MapMetadata {
        super::script_loader::MapMetadata {
            upgrade_definitions: Some(self.definitions.map_definitions.upgrade_definition_base.clone()),
            terrain_definitions: Some(Arc::clone(self.effective_terrain_definitions())),
            road_definitions: Some(self.terrain_road_baseline().clone()),
            armor_definitions: self.current_armor_definitions().cloned(),
            camera_clip_rules: Some(self.view.session_view.camera.clip_policy.current()),
            camera_shake_rules: Some(self.view.session_view.camera.shake_policy.current()),
            camera_rules: Some(self.view.session_view.camera.settings.current()),
            production_energy: Some(*self.production_energy_rules()),
            power_bar_rules: Some(self.power_bar_baseline()),
            body_auto_particle_rules: Some(self.weapons.combat_particles.body_auto_particle_baseline().clone()),
            physics_rules: Some(self.rules.combat_rules.physics_definitions.effective),
            ..Default::default()
        }
    }

    #[cfg(feature = "game_client")]
    fn load_external_heightmap(
        &mut self,
        native: &mut Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<(), String> {
        use game_client::terrain::height_map::HeightMap;
        use crate::game_logic::pathfinding::PathfindingGround;
        let Some(path) = self.heightmap_hint() else { return Ok(()) };
        let Some(name) = path.to_str() else { return Ok(()) };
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
        self.battle.terrain = Some(super::terrain::TerrainData::from_heightmap(
            heightmap, self.battle.bounds.world_min, self.battle.bounds.world_max, border,
        ));
        if self.scenario.map_load.last_map_settings.is_some() {
            let mut effects = native.as_mut().map(|native| native.effects()).unwrap_or_default();
            self.ground_loaded_map_objects_to_terrain(&mut effects);
        }
        self.seed_pathfinding_from_terrain_with_effects_checked(
            &mut native.as_mut().map(|native| native.effects()).unwrap_or_default(),
        ).map_err(|error| error.to_string())?;
        let wall_height = self.pathfind_ai_rules().wall_height;
        let ground = crate::read_or_recover(self.services.world_services.terrain());
        let source = if self.scenario.map_load.map_loaded || ground.has_height_map() {
            PathfindingGround::receiving(ground.geometry())
        } else {
            PathfindingGround::mapless(self.battle.terrain.as_ref(), &self.pathfinding_system.grid)
        };
        self.pathfinding_system.apply_structure_static_blocks(
            self.objects.read().with_players(&self.roster.players).with_team_factory(&self.team_factory),
            wall_height,
            &source,
        );
        Ok(())
    }

    pub(super) fn load_map_contents_with_definition_source_and_progress<F>(
        &mut self,
        map_name: &str,
        definition_source: Option<&str>,
        map_script_difficulty: Option<generals_game_domain::AIDifficulty>,
        water_delivery: Option<&mut dyn FnMut(&generals_sim::terrain::WaterGridState)>,
        mut native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
        campaign_context: crate::save_load::CampaignMapContext,
        mut report_progress: F,
    ) -> Result<bool, String>
    where
        F: FnMut(
            &mut game_engine::common::random_value::RandomState,
            &game_engine::common::audio::script_policy::ScriptAudioPolicy,
            f32,
            &str,
        ) -> Result<(), String>,
    {
        let preloaded_chunky = self.take_owned_chunky_map_preload(map_name);
        if !self.begin_map_admission() {
            return Ok(false);
        }
        let mut profile = crate::save_load::load_profile::LoadProfile::start();
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.26,
            "Preparing map data",
        )?;
        log::info!("Loading map: {}", map_name);
        let load_started = Instant::now();
        if let Err(error) = self.reset_map_contents(map_name, definition_source, &campaign_context)
        {
            log::error!("{error}");
            return Ok(false);
        }

        profile.mark("map_reset");
        // Try to locate the real map file so scripts and future terrain loaders have a source.
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.30,
            "Resolving map resources",
        )?;
        let application_assets = self.application_assets();
        let chunky_result = if let Some(preloaded) = preloaded_chunky {
            preloaded
        } else if let Some(assets) = application_assets.as_ref() {
            let mut assets = crate::lock_or_recover(assets);
            super::script_loader::load_owned_chunky_map(assets.archive_file_system_mut(), map_name)
        } else {
            super::script_loader::load_chunky_map(map_name)
        };
        let chunky = match chunky_result {
            Ok(chunky) => chunky,
            Err(error) => {
                log::error!("Cannot decode map '{map_name}': {error}");
                return Ok(false);
            }
        };
        profile.mark("map_decode");
        let decoded_map = if let Some(chunky) = chunky {
            log::info!(
                "Resolved map '{}' to '{}'",
                map_name,
                chunky.source.display()
            );
            let Some(settings) = self.read_and_admit_map_settings(
                map_name,
                definition_source,
                &chunky,
                application_assets.as_deref(),
                &mut report_progress,
            )?
            else {
                return Ok(false);
            };
            profile.mark("map_settings");
            if !self.build_authored_map(
                map_name,
                &chunky,
                &settings,
                map_script_difficulty,
                water_delivery,
                &mut native,
                &mut report_progress,
            )? {
                return Ok(false);
            }
            Some(chunky)
        } else {
            // Development-only fallback maps: keep the legacy test layout for demos.
            if application_assets.is_none() && matches!(map_name, "TestMap" | "demo_map") {
                log::warn!(
                    "Map '{}' not found on disk; using built-in test layout",
                    map_name
                );
                self.create_test_map();
            } else {
                log::warn!("Map '{}' not found on disk", map_name);
                return Ok(false);
            }
            None
        };

        profile.mark("map_construction");
        if !self.activate_loaded_map(
            map_name,
            decoded_map.as_ref(),
            map_script_difficulty,
            &mut native,
            &mut report_progress,
        )? {
            return Ok(false);
        }
        profile.mark("map_activation");
        log::info!(
            "Map loaded successfully in {:.2}s",
            load_started.elapsed().as_secs_f32()
        );
        Ok(true)
    }

    /// The one-shot preload has been consumed, even for a rejected attempt.
    /// Do not reset the interpreter while the old world still owns callbacks.
    fn begin_map_admission(&mut self) -> bool {
        if !self.objects.registered_is_empty() || self.has_pending_object_removals() {
            log::error!("Map contents require completed outgoing Object retirement");
            return false;
        }
        if self.definitions.object_content.receiving_module_content.is_some() && self.definitions.object_content.receiving_template_baseline.is_none() {
            log::error!("Receiving map admission has no accepted host template baseline");
            return false;
        }
        // The interpreter belongs to the session even when map decoding fails.
        // A loan must be returned before destructive map admission can begin.
        let Some(interpreter) = self.script_interpreter_mut() else {
            log::error!("Map admission requires the receiving script interpreter to be returned");
            return false;
        };
        // ScriptEngine.cpp:5252–5405 resets map state and retains debug controls.
        interpreter.reset_for_map();
        true
    }

    fn build_authored_map(
        &mut self,
        map_name: &str,
        chunky: &ChunkyMap,
        settings: &Arc<InstalledMapSettings>,
        map_script_difficulty: Option<generals_game_domain::AIDifficulty>,
        water_delivery: Option<&mut dyn FnMut(&generals_sim::terrain::WaterGridState)>,
        native: &mut Option<&mut dyn crate::game_logic::NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        self.admit_map_starting_cash(settings.metadata.default_starting_cash);
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.40,
            if self.rules.match_rules.game_mode == GameMode::Shell {
                "Syncing shell runtime"
            } else {
                "Syncing runtime objects"
            },
        )?;
        let sync_started = Instant::now();
        let Some(authored_terrain) = self
            .sync_legacy_runtime_from_fast_chunky_with_water_delivery(
                &chunky.source,
                chunky,
                map_script_difficulty,
                water_delivery,
                native.as_mut().map(|native| {
                    &mut **native as &mut dyn crate::game_logic::NativeMapAdmission
                }),
                Some(&settings.metadata),
                &mut *report_progress,
            )?
        else {
            return Ok(false);
        };
        log::info!(
            "Map '{}' legacy runtime sync finished in {:.2}s (fast path)",
            map_name,
            sync_started.elapsed().as_secs_f32()
        );

        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.46,
            "Preparing terrain heightmap",
        )?;
        if !self.prepare_authored_map_grid(&settings.metadata, authored_terrain) {
            return Ok(false);
        }
        if !self.spawn_authored_placements(map_name, settings, native, report_progress)? {
            return Ok(false);
        }
        self.finish_authored_map_bounds(map_name, native, report_progress)
    }

    /// Both authored and development maps start scripts before initial vision.
    fn activate_loaded_map(
        &mut self,
        map_name: &str,
        decoded_map: Option<&ChunkyMap>,
        map_script_difficulty: Option<generals_game_domain::AIDifficulty>,
        native: &mut Option<&mut dyn crate::game_logic::NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        #[cfg(feature = "game_client")]
        if self.battle.terrain.is_none()
            && let Err(error) = self.load_external_heightmap(native)
        {
            log::error!("Map native child construction rejected: {error}");
            return Ok(false);
        }

        self.start_map_scripts(
            map_name,
            decoded_map,
            map_script_difficulty,
            report_progress,
        )?;
        if !self.start_map_players_and_vision(native)? {
            return Ok(false);
        }
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.96,
            "Map load complete",
        )?;
        Ok(true)
    }

    /// Keep the resolved definition source beside the decoded geometry.
    /// Map rejection stays distinct from a progress callback failure.
    fn read_and_admit_map_settings(
        &mut self,
        map_name: &str,
        definition_source: Option<&str>,
        chunky: &ChunkyMap,
        application_assets: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<Option<Arc<InstalledMapSettings>>, String> {
        // An ordinary bare/virtual name must retain the directory
        // actually resolved by this decode for future saved companions.
        // Saved pristine identities remain explicit, independent from
        // the extracted ChunkyMap geometry source.
        let definition_source = definition_source.map_or_else(
            || chunky.source.to_string_lossy().into_owned(),
            str::to_string,
        );
        self.scenario.map_load.map_definition_source = Some(definition_source.clone());
        let companion_sources = if let Some(assets) = application_assets {
            let mut assets = crate::lock_or_recover(assets);
            match super::script_loader::read_owned_definition_companions(
                assets.archive_file_system_mut(),
                &definition_source,
            ) {
                Ok(sources) => sources,
                Err(error) => {
                    log::error!("Cannot read receiving map definitions: {error}");
                    return Ok(None);
                }
            }
        } else if self.definitions.object_content.receiving_module_content.is_some() {
            match super::script_loader::read_receiving_definition_companions(&definition_source) {
                Ok(sources) => sources,
                Err(error) => {
                    log::error!("Cannot read receiving map definitions: {error}");
                    return Ok(None);
                }
            }
        } else {
            super::script_loader::read_weapon_override_companions(&definition_source)
        };
        // Catalogs consume a slice of texts. Keep paths beside them for the
        // settings parser without cloning the contents of either INI.
        let (paths, sources): (Vec<_>, Vec<_>) = companion_sources.into_iter().unzip();
        if let Err(error) = self.apply_map_companions(&sources) {
            log::error!("{error}");
            return Ok(None);
        }
        let companion_sources: Vec<_> = paths.into_iter().zip(sources).collect();
        if log::log_enabled!(log::Level::Debug)
            && let Some(chunks) = super::script_loader::inspect_map_chunks_from_chunky(chunky)
        {
            log::debug!(
                "Map '{}' contains chunky sections: {}",
                map_name,
                chunks.join(", ")
            );
        }
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.34,
            "Parsing map chunks",
        )?;
        log::info!(
            "Map '{}' parsed: {} TOC entries, body offset {} bytes",
            map_name,
            chunky.toc.len(),
            chunky.body_offset
        );
        let settings_started = Instant::now();
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.36,
            "Reading map settings",
        )?;
        let mut ai_draft = self.definitions.map_definitions.ai_definitions.map_override_draft();
        let mut asset_guard = application_assets.map(|assets| crate::lock_or_recover(assets));
        let parsed = super::script_loader::parse_map_settings_from_loaded_chunky(
            &definition_source,
            chunky,
            self.map_definition_baseline(),
            Some(&mut ai_draft),
            Some(
                self.definitions.object_content.receiving_module_content
                    .as_ref()
                    .map(|content| content.science_facts())
                    .unwrap_or_default(),
            ),
            (application_assets.is_some() || self.definitions.object_content.receiving_module_content.is_some())
                .then_some(companion_sources.as_slice()),
            self.definitions.player_setup.player_template_definitions.is_some(),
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
                return Ok(None);
            }
        };
        if let Err(error) = self.admit_ai_map_overrides(ai_draft) {
            log::warn!("Map AI definition admission failed: {error}");
            return Ok(None);
        }
        if !self.apply_authored_map_settings(map_name, &mut meta) {
            return Ok(None);
        }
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
            self.definitions.map_definitions.terrain_road_definitions
                .install_map(definitions.clone());
        }
        self.scenario.map_load.weather_definition_updates = meta.weather_definition_updates.clone();
        if let Some(rules) = meta.camera_shake_rules {
            if let Err(error) = self.admit_camera_map_shake(rules) {
                log::warn!("Map camera shake admission failed: {error}");
                return false;
            }
        }
        if let Some(rules) = meta.camera_clip_rules {
            self.admit_camera_map_clip(rules);
        }
        if let Some(rules) = meta.camera_rules {
            if let Err(error) = self.admit_camera_map_rules(rules) {
                log::warn!("Map camera rules admission failed: {error}");
                return false;
            }
        }
        if let Some(rules) = meta.physics_rules {
            if let Err(error) = self.admit_physics_map_rules(rules) {
                log::warn!("Map Physics admission failed: {error}");
                return false;
            }
        }
        if let Some(rules) = meta.production_energy {
            self.definitions.map_definitions.production_energy.effective = rules;
        }
        if let Some(rules) = meta.power_bar_rules {
            self.definitions.map_definitions.power_bar_definitions.effective = rules;
        }
        if let Some(rules) = &meta.body_auto_particle_rules {
            self.weapons.combat_particles
                .apply_body_auto_particle_map_rules(rules.clone());
        }
        true
    }

    /// Terrain admission supplies bounds and the height data. Keep all bridge
    /// and movement claims when the receiving path grid changes dimensions.
    fn prepare_authored_map_grid(
        &mut self,
        metadata: &MapMetadata,
        authored_terrain: super::world_players::AuthoredTerrainAdmission,
    ) -> bool {
        let terrain_owner = Arc::clone(self.services.world_services.terrain());
        let heightmap_dimensions = authored_terrain.has_height_map.then(|| {
            let terrain = crate::read_or_recover(&terrain_owner);
            let heights = terrain.height_map();
            let (width, height) = heights.extents();
            (width, height, heights.border_size())
        });
        let blend_tile_data = authored_terrain.blend_tiles;

        let bounds_override =
            super::script_loader::resolved_map_height_bounds(Some(metadata), heightmap_dimensions);
        if let Some((min, max)) = bounds_override {
            self.battle.bounds.world_min = min;
            self.battle.bounds.world_max = max;
            self.battle.bounds.world_width = (max.x - min.x).max(1.0);
            self.battle.bounds.world_height = (max.z - min.z).max(1.0);
        } else {
            self.battle.bounds.world_min = Vec3::new(-self.battle.bounds.world_width * 0.5, 0.0, -self.battle.bounds.world_height * 0.5);
            self.battle.bounds.world_max = Vec3::new(self.battle.bounds.world_width * 0.5, 0.0, self.battle.bounds.world_height * 0.5);
        }
        if let Err(error) = self.initialize_receiving_partition_grid() {
            log::error!("Cannot initialize receiving partition grid: {error}");
            return false;
        }
        // Boundaries are already checked and installed by terrain admission.
        // Keep one resident grid spanning every usable script boundary.
        let (path_width, path_height) = if authored_terrain.has_height_map {
            let terrain = crate::read_or_recover(&terrain_owner);
            let extent = terrain.geometry().maximum_pathfind_extent();
            (
                self.battle.bounds.world_width.max(extent.hi.x - extent.lo.x),
                self.battle.bounds.world_height.max(extent.hi.y - extent.lo.y),
            )
        } else {
            (self.battle.bounds.world_width, self.battle.bounds.world_height)
        };
        let mut pathfinding =
            PathfindingSystem::new_with_origin(self.battle.bounds.world_min, path_width, path_height);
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
                self.battle.environment.ground_surface = super::ground_surface::GroundSurface::from_map(
                    dimensions,
                    tiles,
                    &self.view.terrain_visuals.runtime_road_segments,
                );
            }
            self.battle.terrain = Some(super::terrain::TerrainData::from_authored_map(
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

    fn spawn_authored_placements(
        &mut self,
        map_name: &str,
        settings: &Arc<InstalledMapSettings>,
        native: &mut Option<&mut dyn crate::game_logic::NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        self.scenario.map_load.last_map_settings = Some(Arc::clone(settings));
        let meta = &settings.metadata;
        log::info!(
            "Map '{}' metadata: objects={}, heightmap_hint={:?}, world_min={:?}, world_max={:?}",
            map_name,
            meta.objects.len(),
            meta.heightmap_path,
            meta.world_min,
            meta.world_max
        );
        let objects = &meta.objects;
        if objects.is_empty() {
            return Ok(true);
        }
        if log::log_enabled!(log::Level::Info) {
            let named_count = objects.iter().filter(|obj| obj.name.is_some()).count();
            if named_count > 0 {
                log::info!(
                    "Map '{}' contains {} named object placements",
                    map_name,
                    named_count
                );
            }
        }
        let object_spawn_started = Instant::now();
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.58,
            "Spawning world objects",
        )?;
        // Singleton onCreate actions may already have created
        // objects during PlayerList admission. Preserve them.

        // C++ Recorder::isMultiplayer sees an offline Skirmish
        // owner or multiplayer replay metadata. Network state
        // is outside this offline map-load owner.
        let use_trees = self.current_map_tree_setting();
        let recorder_is_multiplayer = self.rules.match_rules.game_mode == GameMode::Skirmish
            || (self.rules.match_rules.game_mode == GameMode::Replay
                && self.timing.replay_pending.recorder_owned().is_multiplayer());
        let map_player_to_team = self.resolve_map_placement_owners(meta, native)?;

        let mut spawned_object_ids = Vec::with_capacity(objects.len());
        let total_objects = objects.len().max(1) as f32;
        let saved_foundation = self.is_loading_saved_snapshot();
        for (index, obj) in objects.iter().enumerate() {
            if index % 4 == 0 {
                let t = (index as f32 / total_objects).clamp(0.0, 1.0);
                report_progress(
                    &mut self.view.session_view.audio_random,
                    self.queued_audio_events.policy(),
                    0.58 + t * 0.20,
                    "Spawning world objects",
                )?;
            }
            let optimized_tree = self.is_optimized_map_tree(&obj.template);
            if self.should_skip_map_shrubbery(&obj.template, use_trees, recorder_is_multiplayer) {
                continue;
            }
            if obj.is_terrain_endpoint() && (!saved_foundation || !optimized_tree) {
                continue;
            }
            if !optimized_tree && Self::apply_map_object_scorch(obj) {
                continue;
            }

            let mut spawn_position = Vec3::new(obj.position.x, obj.position.z, obj.position.y);
            if let Some(ground_height) =
                self.terrain_ground_height_at(Vec3::new(spawn_position.x, 0.0, spawn_position.z))
            {
                // Match C++ map-object placement: map z-offset sits on top of terrain.
                spawn_position.y += ground_height;
            }
            // GameLogic.cpp:1758–1782, 1836–1848. This map
            // placement has a transient Drawable and no Team
            // validation, Object birth, or path classification.
            if optimized_tree {
                #[cfg(feature = "game_client")]
                if let Some(native) = native.as_mut() {
                    use game_engine::common::system::game_common::normalize_angle;
                    native.place_optimized_tree(
                        self,
                        &obj.template,
                        spawn_position.to_array(),
                        normalize_angle(obj.rotation.unwrap_or(0.0)),
                    )?;
                }
                continue;
            }
            let mut effects = native
                .as_mut()
                .map(|native| native.effects())
                .unwrap_or_default();
            let created = match self.create_placed_map_object_with_effects_checked(
                obj,
                spawn_position,
                &mut effects,
            ) {
                Ok(created) => created,
                Err(error) => {
                    log::error!("Map object construction rejected: {error}");
                    return Ok(false);
                }
            };
            if let Some(birth) = created {
                let id = birth.id;
                if !self.complete_map_placement(obj, birth, &mut effects)? {
                    return Ok(false);
                }
                spawned_object_ids.push((id, index));
            }
        }
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.80,
            "World objects spawned",
        )?;
        let spawned_ids = spawned_object_ids;
        self.scenario.map_load.spawned_map_object_ids = spawned_ids.clone();
        if let Err(error) = self.register_spawned_landmark_bridges_with_effects_checked(
            objects,
            &spawned_ids,
            &mut native
                .as_mut()
                .map(|native| native.effects())
                .unwrap_or_default(),
        ) {
            log::error!("Map native child construction rejected: {error}");
            return Ok(false);
        }
        let side_spawned = self.spawn_side_build_list(&meta.side_builds, &map_player_to_team);
        if side_spawned > 0 {
            log::info!(
                "Spawned {} SidesList build-list objects for '{}'",
                side_spawned,
                map_name
            );
        }
        if let Err(error) = self.spawn_skirmish_starting_units_with_effects_checked(
            &mut native
                .as_mut()
                .map(|native| native.effects())
                .unwrap_or_default(),
        ) {
            log::error!("Map starting object rejected: {error}");
            return Ok(false);
        }
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.82,
            "Finalizing world objects",
        )?;
        self.ensure_non_shell_player_presence_with_effects(
            Some(meta),
            &mut native
                .as_mut()
                .map(|native| native.effects())
                .unwrap_or_default(),
        );
        log::info!(
            "Spawned {} objects from map placement data for '{}' in {:.2}s",
            self.objects.registered_len(),
            map_name,
            object_spawn_started.elapsed().as_secs_f32()
        );
        Ok(true)
    }

    fn resolve_map_placement_owners(
        &mut self,
        meta: &MapMetadata,
        native: &mut Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<HashMap<u32, Team>, String> {
        let objects = &meta.objects;
        let mut map_player_to_team: HashMap<u32, Team> = HashMap::new();
        for obj in objects {
            if obj.is_terrain_endpoint()
                || self.is_optimized_map_tree(&obj.template)
                || self.is_map_shrubbery(&obj.template)
            {
                continue;
            }
            if let Some(pid) = obj.player_id {
                if let Some(team) = obj.team_name.as_deref().and_then(Self::team_from_string) {
                    map_player_to_team.entry(pid).or_insert(team);
                }
            }
        }
        // Seed player→team from skirmish slots when map
        // team_name strings are missing / unparseable (Lone Eagle).
        for (pid, player) in &self.roster.players {
            if *pid == 0 || player.team != Team::Neutral {
                map_player_to_team.entry(*pid).or_insert(player.team);
            }
        }
        // Common skirmish: player 0 human USA, 1 AI GLA.
        if self.uses_lobby_side_foundation() {
            map_player_to_team.entry(0).or_insert(Team::USA);
            map_player_to_team.entry(1).or_insert(Team::GLA);
        }
        // Seed players from map ownership only when no skirmish/host
        // players were already configured. Wiping would destroy
        // apply_skirmish_config slots/AI on Lone Eagle-style loads.
        if !map_player_to_team.is_empty() {
            let general_name = if self.is_loading_saved_snapshot() {
                None
            } else if let Some(native) = native.as_mut() {
                native.general_name()?
            } else {
                None
            };
            let preserve_host_players = (self.uses_lobby_side_foundation()
                || self.rules.match_rules.game_mode == GameMode::SinglePlayer
                || self.prepared_side_identity_is_complete())
                && !self.roster.players.is_empty();
            if preserve_host_players {
                log::info!(
                    "Preserving {} host player(s) across map load (skirmish/SP config)",
                    self.roster.players.len()
                );
                // C++ prepares occupied Skirmish slots from GameInfo,
                // not the authored map's Civilian/player dictionaries.
                if !self.skirmish_or_ai_replay()
                    && (self.uses_lobby_side_foundation()
                        || !self.prepared_side_identity_is_complete())
                {
                    self.apply_host_players_from_sides_list(false, general_name.as_deref());
                }
            } else {
                self.roster.players.clear();
                self.select_local_player(None);
                for (&pid, &team) in &map_player_to_team {
                    let is_local = pid == 0;
                    let name = format!("Player{}", pid + 1);
                    let mut player = Player::new(pid, team, &name, is_local);
                    if let Some(name) = general_name.as_deref() {
                        player.general_name = name.to_owned();
                    }
                    self.roster.players.insert(pid, player);
                }
                let selected = self.roster.players.contains_key(&0).then_some(0);
                self.select_local_player(selected);
                self.apply_host_players_from_sides_list(true, general_name.as_deref());
            }
            self.stash_side_builds_on_host(&meta.side_builds);
        }
        Ok(map_player_to_team)
    }

    /// Property and upgrade callbacks may retire the object. Verify the
    /// original birth after each callback before applying further changes.
    fn complete_map_placement(
        &mut self,
        obj: &PlacedObject,
        birth: super::map_object_team::MapObjectBirth,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> Result<bool, String> {
        let id = birth.id;
        self.apply_update_obj_values_from_map_properties_with_effects(
            id,
            &obj.properties,
            effects,
        )?;
        if let Err(error) = birth.require_current(self) {
            log::error!("Map object retired during authored properties: {error}");
            return Ok(false);
        }
        if obj.unsellable == Some(true) {
            if let Some(created) = self.objects.get_mut(&id) {
                created.set_script_unsellable(true);
            }
        }
        use crate::game_logic::object::ScriptDisable;
        for (value, flag) in [
            (obj.enabled, ScriptDisable::Disabled),
            (obj.powered, ScriptDisable::Underpowered),
        ] {
            if value == Some(false) {
                self.set_owned_script_disable(id, flag, true, effects);
                if let Err(error) = birth.require_current(self) {
                    log::error!("Map object retired during panel flags: {error}");
                    return Ok(false);
                }
            }
        }
        if let Some(indestructible) = obj.indestructible {
            self.set_object_indestructible(id, indestructible);
        }

        self.apply_spawned_object_weather(id, obj.object_weather.unwrap_or(0));

        if let Some(name) = obj.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            self.set_host_object_name(id, name);
        }

        if let Some(rot) = obj.rotation {
            if let Some(created) = self.objects.get_mut(&id) {
                created.set_orientation_with_partition_owner(rot, &mut self.partition_manager);
            }
        }
        if let Some(upgrade) = obj.upgrade.as_deref() {
            // ObjectCreationList encodes upgrade/facing hints in a freeform string.
            // Apply all upgrades separated by commas/semicolons and treat a numeric-only
            // token as a facing override if the chunk omitted rotation.
            let mut applied_facing = false;
            for token in upgrade.split(&[',', ';'][..]) {
                let trimmed = token.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if !applied_facing && obj.rotation.is_none() {
                    if let Ok(angle) = trimmed.parse::<f32>() {
                        if let Some(created) = self.objects.get_mut(&id) {
                            created.set_orientation_with_partition_owner(
                                angle,
                                &mut self.partition_manager,
                            );
                        }
                        applied_facing = true;
                        continue;
                    }
                }
                self.apply_upgrade_to_object_with_effects(id, trimmed, effects);
                if let Err(error) = birth.require_current(self) {
                    log::error!("Map object retired during authored upgrade: {error}");
                    return Ok(false);
                }
            }
        }

        // GameLogic.cpp:1873–1888: properties, layer,
        // BuildComplete, selected Team, path-map admission.
        if let Err(error) = birth.finish(self, effects) {
            log::error!("Map object completion rejected: {error}");
            return Ok(false);
        }
        Ok(true)
    }

    fn finish_authored_map_bounds(
        &mut self,
        map_name: &str,
        native: &mut Option<&mut dyn crate::game_logic::NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        let bounds_started = Instant::now();
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.84,
            "Building world bounds",
        )?;
        #[cfg(feature = "game_client")]
        if self.battle.terrain.is_some() {
            let mut effects = native
                .as_mut()
                .map(|native| native.effects())
                .unwrap_or_default();
            self.ground_loaded_map_objects_to_terrain(&mut effects);
            if let Err(error) = self
                .register_landmark_bridges_from_spawned_objects_with_effects_checked(&mut effects)
            {
                log::error!("Map native child construction rejected: {error}");
                return Ok(false);
            }
            let terrain_owner = self.services.world_services.terrain().clone();
            let terrain = crate::read_or_recover(&terrain_owner);
            let ground_source =
                crate::game_logic::pathfinding::PathfindingGround::receiving(terrain.geometry());
            let mut has_bridges = false;
            terrain.for_each_bridge(|_| has_bridges = true);
            if has_bridges {
                self.refresh_owned_bridge_pathfinder_states_with_ground(&ground_source);
                self.pathfinding_system.grid.rebuild_terrain_zones();
                self.pathfinding_system.grid.rebuild_path_zones();
            }
            let wall_height = self.pathfind_ai_rules().wall_height;
            self.pathfinding_system.apply_structure_static_blocks(
                self.objects
                    .read()
                    .with_players(&self.roster.players)
                    .with_team_factory(&self.team_factory),
                wall_height,
                &ground_source,
            );
        }

        self.refresh_receiving_object_map_status();
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.88,
            "Initializing shroud and pathfinding",
        )?;
        log::info!(
            "Map '{}' bounds/terrain/shroud hookup finished in {:.2}s",
            map_name,
            bounds_started.elapsed().as_secs_f32()
        );
        Ok(true)
    }

    fn start_map_scripts(
        &mut self,
        map_name: &str,
        decoded_map: Option<&ChunkyMap>,
        map_script_difficulty: Option<generals_game_domain::AIDifficulty>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<(), String> {
        // C++ Pathfinder::newMap marks the classified grid ready before
        // mission scripts and starting-object creation can move actors.
        self.pathfinding_system.map_ready = true;
        let scripts_started = Instant::now();
        report_progress(
            &mut self.view.session_view.audio_random,
            self.queued_audio_events.policy(),
            0.92,
            "Initializing mission scripts",
        )?;
        self.initialize_scripts_with_map_data_and_difficulty(
            map_name,
            decoded_map,
            map_script_difficulty,
        );
        // C++ GameLogic.cpp:1436-1459 startNewGame always adds the ReplayObserver
        // side (the GAME_REPLAY exclusion is commented out), and :1703-1705
        // permanently reveals the map for it regardless of mode.
        self.install_replay_observer_side();
        self.reveal_replay_observer_map();
        // C++ GameLogic.cpp:1714-1729 occupied observer-template slots get a
        // permanent reveal; other slot players reveal when shroud is off in MP.
        self.reveal_lobby_slot_players_after_map_load();
        if matches!(
            self.rules.match_rules.game_mode,
            GameMode::Skirmish
                | GameMode::Multiplayer
                | GameMode::Lan
                | GameMode::Internet
                | GameMode::Replay
        ) {
            // C++ GameLogic.cpp:1479-1532 startNewGame installs MultiplayerScripts.scb
            // for multiplayer sessions, skirmish, and skirmish/multiplayer replays (numTeams > 1).
            self.install_multiplayer_scripts_if_needed();
        }
        if matches!(self.rules.match_rules.game_mode, GameMode::Replay) {
            self.apply_replay_observer_as_local_player();
        }
        log::info!(
            "Map '{}' script init finished in {:.2}s",
            map_name,
            scripts_started.elapsed().as_secs_f32()
        );
        Ok(())
    }

    fn start_map_players_and_vision(
        &mut self,
        native: &mut Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<bool, String> {
        // GameLogic.cpp:1911–1982 places GameInfo slot starters for fresh
        // lobby games. Campaign objects belong to the authored map.
        if self.uses_lobby_side_foundation() && !self.is_loading_saved_snapshot() {
            self.rebind_host_ai_after_map_load();
            // C++ GameLogic.cpp placeObjectAtPosition loop for PlayerTemplate StartingUnitN.
            // Without this, Lone Eagle-style maps keep buildings but no dozers/workers.
            if let Err(error) = self.spawn_skirmish_starting_units_with_effects_checked(
                &mut native
                    .as_mut()
                    .map(|native| native.effects())
                    .unwrap_or_default(),
            ) {
                log::error!("Map starting object rejected: {error}");
                return Ok(false);
            }
        }

        // C++ TerrainLogic.cpp:2589 TheRadar->newMap after bounds, then
        // re-add live objects. Stay off sides_list / polygon.
        self.host_radar_on_map_loaded_with_effects(
            &mut native
                .as_mut()
                .map(|native| native.effects())
                .unwrap_or_default(),
        );

        // GameLogic.cpp2060: initial PartitionManager::update before the
        // first script frame. Constructors only attached dirty modules.
        self.update_owned_partition_with_effects(
            &mut native
                .as_mut()
                .map(|native| native.effects())
                .unwrap_or_default(),
        )
        .map_err(|error| error.to_string())?;

        // GameLogic.cpp:2069-2071 final step: PlayerList::newMap, unless
        // loading a saved game.
        if !self.is_loading_saved_snapshot() {
            self.new_map_owned_ai_with_effects(
                &mut native
                    .as_mut()
                    .map(|native| native.effects())
                    .unwrap_or_default(),
            )
            .map_err(|error| error.to_string())?;
        }

        self.scenario.map_load.map_loaded = true;
        if let Some(draw_sky_box) = self
            .last_parsed_map_settings_ref()
            .and_then(|settings| settings.draw_sky_box)
        {
            self.mission.script_hud.script_skybox_enabled = draw_sky_box;
        }
        // C++ start-of-match: reveal FOW around loaded units/structures
        // immediately so build placement / presentation FOW are not stuck LBC_SHROUD
        // until the first logic tick. Same XZ→shroud mapping as update path.
        {
            self.update_main_crate_vision();
        }
        Ok(true)
    }

    /// Load a map without external progress reporting.
    pub fn load_map(&mut self, map_name: &str) -> bool {
        self.load_map_with_progress(map_name, |_progress, _phase| {})
    }

    /// Admit a map using campaign metadata selected by the receiving session.
    /// This keeps mission objectives and victory rules tied to that session
    /// without consulting ambient campaign state.
    pub fn load_map_with_campaign_context(
        &mut self,
        map_name: &str,
        campaign_context: crate::save_load::CampaignMapContext,
    ) -> bool {
        self.load_map_with_campaign_context_and_progress_and_native_checked(
            map_name,
            campaign_context,
            |_, _, _, _| Ok(()),
            None,
        )
        .unwrap_or_else(|error| {
            log::error!("Map admission failed: {error}");
            false
        })
    }

    /// Load a requested map, then an explicit fallback, returning the identity
    /// that actually loaded. `None` means neither attempt produced a playable
    /// map; it is deliberately not an alias for the fallback name.
    #[inline]
    pub fn load_map_or_fallback(&mut self, map_name: &str, fallback: &str) -> Option<String> {
        self.load_map_or_fallback_with_progress(map_name, fallback, |_progress, _phase| {})
    }

    /// Load a requested map, then an explicit fallback, while exposing the
    /// real map-load milestones from each attempt. The fallback order and
    /// successful-tail requirement intentionally match `load_map_or_fallback`.
    #[inline]
    pub fn load_map_or_fallback_with_progress<F>(
        &mut self,
        map_name: &str,
        fallback: &str,
        mut report_progress: F,
    ) -> Option<String>
    where
        F: FnMut(f32, &str),
    {
        self.load_map_or_fallback_with_progress_and_native(
            map_name,
            fallback,
            report_progress,
            None,
        )
    }

    pub fn load_map_or_fallback_with_progress_and_native<F>(
        &mut self,
        map_name: &str,
        fallback: &str,
        mut report_progress: F,
        mut native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Option<String>
    where
        F: FnMut(f32, &str),
    {
        self.load_map_or_fallback_with_progress_and_native_checked(
            map_name,
            fallback,
            |_, _audio_policy, value, phase| {
                report_progress(value, phase);
                Ok(())
            },
            native,
        )
        .unwrap_or_else(|error| {
            log::error!("Map fallback admission failed: {error}");
            None
        })
    }

    pub(crate) fn load_map_or_fallback_with_progress_and_native_checked<F>(
        &mut self,
        map_name: &str,
        fallback: &str,
        report_progress: F,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<Option<String>, String>
    where
        F: FnMut(
            &mut game_engine::common::random_value::RandomState,
            &game_engine::common::audio::script_policy::ScriptAudioPolicy,
            f32,
            &str,
        ) -> Result<(), String>,
    {
        self.load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked(
            map_name,
            fallback,
            crate::save_load::CampaignMapContext::default(),
            crate::save_load::CampaignMapContext::default(),
            report_progress,
            native,
        )
    }

    pub(crate) fn load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked<F>(
        &mut self,
        map_name: &str,
        fallback: &str,
        requested_campaign_context: crate::save_load::CampaignMapContext,
        fallback_campaign_context: crate::save_load::CampaignMapContext,
        mut report_progress: F,
        mut native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<Option<String>, String>
    where
        F: FnMut(
            &mut game_engine::common::random_value::RandomState,
            &game_engine::common::audio::script_policy::ScriptAudioPolicy,
            f32,
            &str,
        ) -> Result<(), String>,
    {
        // One admission owns both attempts. Capture the receiving difficulty
        // before either attempt resets map runtime.
        let difficulty = self.script_interpreter().map(|runtime| runtime.frame().difficulty);
        if self.load_map_with_script_difficulty_and_native_checked(
            map_name,
            difficulty,
            requested_campaign_context,
            |random, audio_policy, progress, phase| {
                report_progress(random, audio_policy, progress, phase)
            },
            native
                .as_mut()
                .map(|native| &mut **native as &mut dyn crate::game_logic::NativeMapAdmission),
        )? && self.scenario.map_load.map_loaded
        {
            return Ok(Some(self.scenario.map_load.map_name.clone()));
        }

        // Do not pretend a second attempt occurred when the requested identity
        // already was the fallback. More importantly, never report a fallback
        // name unless that attempt really reached the successful load tail.
        if map_name != fallback
            && self.load_map_with_script_difficulty_and_native_checked(
                fallback,
                difficulty,
                fallback_campaign_context,
                |random, audio_policy, progress, phase| {
                    report_progress(random, audio_policy, progress, phase)
                },
                native
                    .as_mut()
                    .map(|native| &mut **native as &mut dyn crate::game_logic::NativeMapAdmission),
            )?
            && self.scenario.map_load.map_loaded
        {
            return Ok(Some(self.scenario.map_load.map_name.clone()));
        }

        // No world is available. Clear the transient identity set at the start
        // of either failed attempt so UI/save/render callers cannot describe an
        // unloaded map as the active match.
        self.scenario.map_load.map_name.clear();
        self.scenario.map_load.map_loaded = false;
        Ok(None)
    }
}

/// Presentation identity for C++ `W3DBridge::load` (`W3DBridgeBuffer.cpp:182-191`).
/// Unit-separated so map template names stay unambiguous.
pub(crate) fn encode_authored_bridge_visual(
    template_name: &str,
    model_name: &str,
    scale: f32,
    towers: [&str; 4],
) -> String {
    format!(
        "AUTHBR\u{1f}{template_name}\u{1f}{model_name}\u{1f}{scale}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
        towers[0], towers[1], towers[2], towers[3]
    )
}

/// C++ PlayerList.cpp:167-199.
pub(in super::super) fn apply_logic_player_list_relationships(
    logic_list: &mut LogicPlayerList,
    side_dicts: &[Dict],
) {
    let mut name_to_index: HashMap<String, i32> = HashMap::new();
    for dict in side_dicts {
        let name = dict.get_ascii_string(key_player_name());
        if name.is_empty() {
            continue;
        }
        if let Some(player) = logic_list.find_player_by_name(&name) {
            if let Ok(guard) = player.read() {
                name_to_index.insert(name, guard.get_player_index());
            }
        }
    }
    for dict in side_dicts {
        let name = dict.get_ascii_string(key_player_name());
        let Some(&index) = name_to_index.get(&name) else {
            continue;
        };
        let Some(player_arc) = logic_list.get_player(index) else {
            continue;
        };
        let Ok(mut player) = player_arc.write() else {
            continue;
        };
        for token in dict
            .get_ascii_string(key_player_enemies())
            .split_whitespace()
        {
            if let Some(&enemy) = name_to_index.get(token) {
                player.set_player_relationship_by_index(
                    enemy,
                    game_engine::common::game_common::Relationship::Enemies,
                );
            }
        }
        for token in dict
            .get_ascii_string(key_player_allies())
            .split_whitespace()
        {
            if let Some(&ally) = name_to_index.get(token) {
                player.set_player_relationship_by_index(
                    ally,
                    game_engine::common::game_common::Relationship::Allies,
                );
            }
        }
        // C++ PlayerList.cpp:196-199: self & neutral are applied last, after
        // the authored enemy/ally lists, so they always win.
        player.set_player_relationship_by_index(index, game_engine::common::game_common::Relationship::Allies);
        if index != 0 {
            player.set_player_relationship_by_index(0, game_engine::common::game_common::Relationship::Neutral);
        }

    }
}

pub(in super::super) fn load_multiplayer_scripts_scb(world: &GameLogic) -> Option<ScriptList> {
    use game_engine::common::system::DataChunkInput;
    use game_engine::common::system::file::FileAccess;
    use generals_sim::scripting::chunk_codec::{ScriptListReadInfo, parse_player_scripts_list_chunk};

    const VIRTUAL: &str = "Data\\Scripts\\MultiplayerScripts.scb";
    let common = world.services.world_services.common();
    let data = common
        .application
        .file_system
        .lock()
        .ok()?
        .open_mounted_file(VIRTUAL, FileAccess::READ.combine(FileAccess::BINARY))?
        .read_entire_and_close()
        .ok()?;
    // Both the script opcode table and the decoded names belong to the
    // interpreter receiving the scenario.
    let templates = world.script_interpreter()?.template_lookup();
    let mut names = crate::lock_or_recover(&common.name_key_namespace);
    let mut input = DataChunkInput::with_namespace(data, &mut names);
    let services = world.services.world_services.clone();
    let mut read_info =
        ScriptListReadInfo::with_templates(templates, move || services.allocate_script_group());
    input.register_parser("PlayerScriptsList", "", parse_player_scripts_list_chunk);
    if !input.parse(&mut read_info) {
        return None;
    }
    read_info.lists.into_iter().next().map(|boxed| *boxed)
}

pub(in super::super) fn clear_live_campaign_victorious_for_new_game(world: &GameLogic) {
    if let Some(interpreter) = world.script_interpreter() {
        interpreter.presentation().set_campaign_victorious(false);
    }
}

#[cfg(feature = "game_client")]
pub(in super::super) fn apply_cpp_heightmap_xy_and_border(
    heightmap: &mut game_client::terrain::height_map::HeightMap,
    map_border: i32,
) {
    use generals_sim::terrain::MAP_XY_FACTOR;
    // WorldHeightMap.cpp866-873 preserves the authored border; pre-v3 is zero.
    heightmap.scale = MAP_XY_FACTOR;
    heightmap.border_size = map_border;
}

#[cfg(test)]
mod owned_chunky_preload_tests {
    use super::*;

    #[test]
    fn cancelled_settings_read_stops_before_terrain_and_returns_the_progress_error() {
        let mut out = game_engine::common::system::DataChunkOutput::new();
        out.open_data_chunk("HeightMapData", 3);
        for value in [21, 21, 1, 441] {
            out.write_int(value);
        }
        for _ in 0..441 {
            out.write_byte(3);
        }
        out.close_data_chunk();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("Cancel.map");
        std::fs::write(&path, out.into_ckmp_bytes()).unwrap();
        let mut world = GameLogic::new();
        let mut phases = Vec::new();
        let error = world.load_map_with_progress_and_native_checked(
            path.to_str().unwrap(),
            |_, _, progress, phase| {
                phases.push(progress);
                if phase == "Reading map settings" {
                    return Err("cancelled by caller".to_owned());
                }
                Ok(())
            },
            None,
        ).unwrap_err();
        assert_eq!(error, "cancelled by caller");
        assert_eq!(phases, [0.26, 0.30, 0.34, 0.36]);
        assert!(!world.scenario.map_load.map_loaded);
        assert!(world.scenario.map_load.last_map_settings.is_none());
        assert!(world.script_interpreter().is_some());
    }

    #[test]
    fn owned_chunky_preload_is_keyed_and_consumed_once() {
        let mut world = GameLogic::new();

        world.install_owned_chunky_map_preload("wanted.map", Ok(None));
        assert!(world.take_owned_chunky_map_preload("other.map").is_none());
        // A mismatched lookup drops the one-shot preload instead of leaving
        // bytes alive for a later same-name attempt.
        assert!(world.take_owned_chunky_map_preload("wanted.map").is_none());

        world.install_owned_chunky_map_preload("wanted.map", Ok(None));
        assert!(world.take_owned_chunky_map_preload("wanted.map").is_some());
        assert!(world.take_owned_chunky_map_preload("wanted.map").is_none());
    }
}

#[cfg(test)]
#[path = "map_interpreter_lifetime_tests.rs"]
mod map_interpreter_lifetime_tests;
