//! Map row ownership, placement, lifecycle callbacks and bridge construction.
use super::*;

impl GameLogic {
    /// Authored placements in map order, including scenery without a live actor.
    /// Borrow the same map that supplied this match's spawn and grounding rows.
    pub fn map_placements(&self) -> &[PlacedObject] {
        self.scenario
            .map_load
            .last_map_settings
            .as_ref()
            .map_or(&[], |settings| settings.metadata.objects.as_slice())
    }

    pub(super) fn ground_loaded_map_objects_to_terrain(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let Some(settings) = self.scenario.map_load.last_map_settings.as_ref() else {
            return;
        };
        // Sample the entire placement list before moving any object or firing effects.
        let grounded: Vec<_> = self
            .scenario
            .map_load
            .spawned_map_object_ids
            .iter()
            .map(|&(id, index)| {
                let pos = &settings.metadata.objects[index].position;
                let mut at = Vec3::new(pos.x, 0.0, pos.y);
                at.y = pos.z + self.terrain_ground_height_at(at).unwrap_or(0.0);
                (id, at)
            })
            .collect();
        let frame = self.timing.frame;
        for (id, at) in grounded {
            if self.set_owned_object_position_with_effects(id, at, frame, effects)
                && let Some(object) = self.objects.get_mut(&id)
            {
                object.set_ground_height_residual(at.y, true);
            }
        }
    }

    pub(super) fn spawn_authored_placements(
        &mut self,
        map_name: &str,
        settings: &Arc<InstalledMapSettings>,
        native: &mut Option<&mut dyn NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        self.scenario.map_load.last_map_settings = Some(Arc::clone(settings));
        let meta = &settings.metadata;
        Self::log_placement_summary(map_name, meta);
        let objects = &meta.objects;
        if objects.is_empty() {
            return Ok(true);
        }
        let object_spawn_started = Instant::now();
        self.map_progress(report_progress, 0.58, "Spawning world objects")?;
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

        let Some(spawned_ids) = self.spawn_map_rows(
            objects,
            use_trees,
            recorder_is_multiplayer,
            native,
            report_progress,
        )?
        else {
            return Ok(false);
        };
        self.map_progress(report_progress, 0.80, "World objects spawned")?;
        self.scenario.map_load.spawned_map_object_ids = spawned_ids.clone();
        if let Err(error) = self.register_spawned_landmark_bridges_with_effects_checked(
            objects,
            &spawned_ids,
            &mut map_effects(native),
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
        if let Err(error) =
            self.spawn_skirmish_starting_units_with_effects_checked(&mut map_effects(native))
        {
            log::error!("Map starting object rejected: {error}");
            return Ok(false);
        }
        self.map_progress(report_progress, 0.82, "Finalizing world objects")?;
        self.ensure_non_shell_player_presence_with_effects(Some(meta), &mut map_effects(native));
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
        native: &mut Option<&mut dyn NativeMapAdmission>,
    ) -> Result<HashMap<u32, Team>, String> {
        let map_player_to_team = self.placement_teams(meta);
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
        birth: super::super::map_object_team::MapObjectBirth,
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
        if obj.unsellable == Some(true)
            && let Some(created) = self.objects.get_mut(&id)
        {
            created.set_script_unsellable(true);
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

        if let Some(rot) = obj.rotation
            && let Some(created) = self.objects.get_mut(&id)
        {
            created.set_orientation_with_partition_owner(rot, &mut self.partition_manager);
        }
        if !self.apply_placement_upgrades(obj, &birth, effects) {
            return Ok(false);
        }

        // GameLogic.cpp:1873–1888: properties, layer,
        // BuildComplete, selected Team, path-map admission.
        if let Err(error) = birth.finish(self, effects) {
            log::error!("Map object completion rejected: {error}");
            return Ok(false);
        }
        Ok(true)
    }

    pub(super) fn finish_authored_map_bounds(
        &mut self,
        map_name: &str,
        native: &mut Option<&mut dyn NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        let bounds_started = Instant::now();
        self.map_progress(report_progress, 0.84, "Building world bounds")?;
        // Pathfinder::newMap classifies the post-placement roster. A match
        // without a view still needs the same docks, bridges and footprints.
        if self.battle.terrain.is_some() {
            let mut effects = map_effects(native);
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
        self.map_progress(report_progress, 0.88, "Initializing shroud and pathfinding")?;
        log::info!(
            "Map '{}' bounds/terrain/shroud hookup finished in {:.2}s",
            map_name,
            bounds_started.elapsed().as_secs_f32()
        );
        Ok(true)
    }

    fn spawn_map_rows(
        &mut self,
        objects: &[PlacedObject],
        use_trees: bool,
        recorder_is_multiplayer: bool,
        native: &mut Option<&mut dyn NativeMapAdmission>,
        report_progress: &mut MapProgress<'_>,
    ) -> Result<Option<Vec<(ObjectId, usize)>>, String> {
        let mut spawned_object_ids = Vec::with_capacity(objects.len());
        let total_objects = objects.len().max(1) as f32;
        let saved_foundation = self.is_loading_saved_snapshot();
        for (index, obj) in objects.iter().enumerate() {
            if index % 4 == 0 {
                let t = (index as f32 / total_objects).clamp(0.0, 1.0);
                self.map_progress(report_progress, 0.58 + t * 0.20, "Spawning world objects")?;
            }
            // Look up the current template per row. Spawning a previous row may have installed it.
            let template = self.definitions.templates.get(&obj.template);
            let optimized_tree = template.is_some_and(ThingTemplate::is_optimized_map_tree);
            if !crate::game_logic::lighting_rules::map_object_allowed_by_tree_lod(
                template.is_some_and(ThingTemplate::is_map_shrubbery),
                use_trees,
                recorder_is_multiplayer,
            ) {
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
            let mut effects = map_effects(native);
            let created = match self.create_placed_map_object_with_effects_checked(
                obj,
                spawn_position,
                &mut effects,
            ) {
                Ok(created) => created,
                Err(error) => {
                    log::error!("Map object construction rejected: {error}");
                    return Ok(None);
                }
            };
            if let Some(birth) = created {
                let id = birth.id;
                if !self.complete_map_placement(obj, birth, &mut effects)? {
                    return Ok(None);
                }
                spawned_object_ids.push((id, index));
            }
        }
        Ok(Some(spawned_object_ids))
    }

    fn apply_placement_upgrades(
        &mut self,
        obj: &PlacedObject,
        birth: &super::super::map_object_team::MapObjectBirth,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let id = birth.id;
        if let Some(upgrade) = obj.upgrade.as_deref() {
            // ObjectCreationList encodes upgrade/facing hints in a freeform string.
            // Apply all upgrades separated by commas/semicolons and treat a numeric-only
            // token as a facing override if the chunk omitted rotation.
            let mut applied_facing = false;
            for token in upgrade.split([',', ';']) {
                let trimmed = token.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if !applied_facing
                    && obj.rotation.is_none()
                    && let Ok(angle) = trimmed.parse::<f32>()
                {
                    if let Some(created) = self.objects.get_mut(&id) {
                        created.set_orientation_with_partition_owner(
                            angle,
                            &mut self.partition_manager,
                        );
                    }
                    applied_facing = true;
                    continue;
                }
                self.apply_upgrade_to_object_with_effects(id, trimmed, effects);
                if let Err(error) = birth.require_current(self) {
                    log::error!("Map object retired during authored upgrade: {error}");
                    return false;
                }
            }
        }

        true
    }

    fn placement_teams(&self, meta: &MapMetadata) -> HashMap<u32, Team> {
        let objects = &meta.objects;
        let mut map_player_to_team: HashMap<u32, Team> = HashMap::new();
        for obj in objects {
            if obj.is_terrain_endpoint()
                || self
                    .definitions
                    .templates
                    .get(&obj.template)
                    .is_some_and(|template| {
                        template.is_optimized_map_tree() || template.is_map_shrubbery()
                    })
            {
                continue;
            }
            if let Some(pid) = obj.player_id
                && let Some(team) = obj.team_name.as_deref().and_then(Self::team_from_string)
            {
                map_player_to_team.entry(pid).or_insert(team);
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
        map_player_to_team
    }

    fn log_placement_summary(map_name: &str, meta: &MapMetadata) {
        log::info!(
            "Map '{}' metadata: objects={}, heightmap_hint={:?}, world_min={:?}, world_max={:?}",
            map_name,
            meta.objects.len(),
            meta.heightmap_path,
            meta.world_min,
            meta.world_max
        );
        if log::log_enabled!(log::Level::Info) {
            let named_count = meta.objects.iter().filter(|obj| obj.name.is_some()).count();
            if named_count > 0 {
                log::info!(
                    "Map '{}' contains {} named object placements",
                    map_name,
                    named_count
                );
            }
        }
    }
}
