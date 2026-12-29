//! Object-definition template construction and authored metadata.
use super::*;

impl GameLogic {
    /// The effective receiving Body initializes maximum/current health before
    /// callbacks, independently of any curated host adapter for the same name.
    pub(super) fn apply_authored_body_definition(
        template: &mut ThingTemplate,
        definition: &ObjectDefinition,
    ) {
        template.body.body_initial_health = None;
        template.body.body_definition_error = None;
        // ActiveBody is initialized before any onCreate/onBuildComplete callback.
        // Retain the effective receiving module rather than discovering InitialHealth
        // from whichever Core factory happens to be installed at construction.
        template.body.highlander_body = definition
            .behavior_modules
            .iter()
            .any(|module| module.class_name.eq_ignore_ascii_case("HighlanderBody"));
        template.body.body_kind = definition.behavior_modules.iter().find_map(|module| {
            crate::game_logic::thing::BodyKind::from_module_class(&module.class_name)
        });
        if let Some(body) = definition.behavior_modules.iter().find(|module| {
            [
                "ActiveBody",
                "StructureBody",
                "HighlanderBody",
                "ImmortalBody",
                "HiveStructureBody",
                "UndeadBody",
            ]
            .iter()
            .any(|name| module.class_name.eq_ignore_ascii_case(name))
        }) {
            // Both Body values default independently to zero in C++.
            // A native zero maximum is data, not a missing bootstrap health.
            // Resolved inherited modules already contain inherited values here.
            match body.attribute("MaxHealth") {
                None => {
                    template.set_health(0.0);
                }
                Some(value) => match game_engine::common::ini::INI::parse_real(value.trim()) {
                    Ok(health) if health.is_finite() => {
                        template.set_health(health);
                    }
                    _ => {
                        template.body.body_definition_error =
                            Some(format!("invalid {} MaxHealth: {value}", body.class_name));
                    }
                },
            }
            match body.attribute("InitialHealth") {
                None => template.body.body_initial_health = Some(0.0),
                Some(value) => match game_engine::common::ini::INI::parse_real(value.trim()) {
                    Ok(health) if health.is_finite() => template.body.body_initial_health = Some(health),
                    _ => {
                        template.body.body_definition_error = Some(format!(
                            "invalid {} InitialHealth: {value}",
                            body.class_name
                        ))
                    }
                },
            }
        }
    }

    /// Move the actual ordered producer into a fresh initialized session.
    /// Captured definitions and their namespace are never recovered by name
    /// from a process-wide factory or rebuilt during Object creation.
    pub(crate) fn admit_receiving_module_content(
        &mut self,
        source: crate::assets::ReceivingObjectContent,
    ) -> Result<(), String> {
        self.admit_receiving_module_content_with_weapons(source, None)
    }

    /// Admit an ordered Object INI stream into this session. This entry point
    /// is for content without external science or command definitions; normal
    /// application startup supplies those catalogs along with its source.
    pub fn admit_object_ini_sources<I>(&mut self, sources: I) -> Result<(), game_engine::common::thing::module_factory::ReceivingModuleError>
    where
        I: IntoIterator<Item = (String, String)>,
    {
        self.admit_receiving_module_content(crate::assets::ReceivingObjectContent::from_sources(
            sources,
        )?).map_err(Into::into)
    }

    /// Admit the ordered startup owner and its application-specific catalogs.
    pub fn admit_startup_content(
        &mut self,
        content: crate::assets::ReceivingStartupContent,
    ) -> Result<(), String> {
        self.admit_receiving_module_content_with_weapons(content.objects, Some(content.weapons))
    }

    /// Put edited definitions in place of this session's, between matches. On
    /// an error the definitions that worked stay.
    pub(crate) fn replace_startup_content(
        &mut self,
        content: crate::assets::ReceivingStartupContent,
    ) -> Result<(), String> {
        let modules = self.definitions.object_content.receiving_module_content.take();
        let objects = self.definitions.object_content.receiving_object_definitions.take();
        let templates = std::mem::take(&mut self.definitions.templates);
        let weapons = (self.rules.combat_rules.weapon_definition_base.clone(), self.rules.combat_rules.weapon_definitions.clone());
        let projectiles = self.rules.combat_rules.projectile_definitions.clone();
        let result = self.admit_startup_content(content);
        if result.is_err() {
            self.definitions.object_content.receiving_module_content = modules;
            self.definitions.object_content.receiving_object_definitions = objects;
            self.definitions.templates = templates;
            (self.rules.combat_rules.weapon_definition_base, self.rules.combat_rules.weapon_definitions) = weapons;
            self.rules.combat_rules.projectile_definitions = projectiles;
            self.invalidate_build_facility_template_names_cache();
        }
        result
    }

    /// The caller supplies the weapon snapshot from its own asset service.
    /// No process-wide asset manager is selected while admitting a session.
    pub(crate) fn admit_receiving_module_content_with_weapons(
        &mut self,
        source: crate::assets::ReceivingObjectContent,
        weapons: Option<generals_sim::weapon::WeaponCatalog>,
    ) -> Result<(), String> {
        if self.definitions.object_content.receiving_module_content.is_some() || !self.objects.registered_is_empty() {
            return Err("Receiving module content must be admitted before live Objects".into());
        }
        // The opaque producer pairs both projections from identical ordered
        // source bytes. Reject a missing incoming authored identity before
        // replacing even the fresh world's current definition projection.
        for (name, template) in &self.definitions.templates {
            if template.modules.receiving_object_definition.is_some()
                && source.module_content().admitted_template(name).is_none()
            {
                return Err(format!(
                    "Authored host template '{name}' is absent from its originating module content"
                ));
            }
        }
        let (content, projections) = source.into_parts();
        if let Some(weapons) = weapons {
            self.admit_weapon_catalog_from_projections(weapons, &projections)?;
        }
        let projectile_candidate =
            crate::game_logic::projectile_definitions::ProjectileDefinitions::from_effective_definitions(
                projections.rows().map(|row| (row.name.as_str(), row.as_ref())),
                self.rules.combat_rules.physics_definitions.effective.gravity,
            )?
            .with_locomotors(self.rules.combat_rules.locomotor_definitions.receiving());
        self.definitions.templates.clear();
        self.invalidate_build_facility_template_names_cache();
        self.setup_templates();
        let definition_arcs: Vec<std::sync::Arc<ObjectDefinition>> =
            projections.rows().cloned().collect();
        self.definitions.object_content.receiving_object_definitions = Some(projections);
        self.seed_asset_definition_templates_from_arcs(&definition_arcs, None, Some(&content))?;
        self.rules.combat_rules.projectile_definitions = projectile_candidate;
        self.definitions.object_content.receiving_module_content = Some(content);
        self.refresh_receiving_client_templates();
        self.definitions.object_content.receiving_map_overrides_applied = false;
        self.definitions.object_content.receiving_template_baseline =
            Some(crate::game_logic::game_logic::host::ReceivingTemplateBaseline::MatchesLive);
        Ok(())
    }

    /// Resolve an already admitted immutable definition before Object creation.
    /// An authored miss is an error; only uncaptured programmatic definitions
    /// can select the explicit Compatibility presentation route.
    pub(crate) fn admit_object_client_template(&mut self, name: &str) -> Result<(), String> {
        let template = self
            .definitions.templates
            .get(name)
            .ok_or_else(|| format!("Missing receiving Object template {name}"))?;
        if self.definitions.object_content.receiving_module_content.is_none() {
            if template.modules.receiving_object_definition.is_none() {
                return Ok(());
            }
            return Err(format!(
                "Authored Object '{name}' has no admitted receiving module definition"
            ));
        }
        let plan = self
            .definitions.object_content.receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(name))
            .ok_or_else(|| {
                format!("Authored Object '{name}' has no admitted receiving module definition")
            })?;

        let template = self
            .definitions.templates
            .get_mut(name)
            .expect("template loan ended above");
        template.bind_receiving_template_facts(
            &plan,
            self.definitions.object_content.receiving_module_content
                .as_ref()
                .expect("receiving branch retained owner"),
        )?;
        template.install_receiving_client_plan(plan);
        Ok(())
    }

    pub(in super::super::super) fn should_track_player_stats(&self) -> bool {
        self.get_total_play_time() > 0.0 || self.timing.frame > 0
    }

    pub(in super::super::super) fn live_score_counts_as_unit_create(obj: &Object) -> bool {
        !obj.is_kind_of(KindOf::Structure)
            && (obj.is_kind_of(KindOf::Infantry) || obj.is_kind_of(KindOf::Vehicle))
            && (obj.is_kind_of(KindOf::Score) || obj.is_kind_of(KindOf::ScoreCreate))
    }

    pub(in super::super::super) fn live_score_counts_as_building_create(obj: &Object) -> bool {
        obj.is_kind_of(KindOf::Structure)
            && (obj.is_kind_of(KindOf::Score) || obj.is_kind_of(KindOf::ScoreCreate))
    }

    pub(in super::super::super) fn live_score_counts_as_unit_destroy(obj: &Object) -> bool {
        !obj.is_kind_of(KindOf::Structure)
            && (obj.is_kind_of(KindOf::Infantry) || obj.is_kind_of(KindOf::Vehicle))
            && (obj.is_kind_of(KindOf::Score) || obj.is_kind_of(KindOf::ScoreDestroy))
    }

    pub(in super::super::super) fn live_score_counts_as_building_destroy(obj: &Object) -> bool {
        obj.is_kind_of(KindOf::Structure)
            && (obj.is_kind_of(KindOf::Score) || obj.is_kind_of(KindOf::ScoreDestroy))
    }

    pub(in super::super::super) fn record_unit_production(&mut self, object_id: ObjectId) {
        if !self.should_track_player_stats() {
            return;
        }
        if !self.is_scoring_enabled() {
            return;
        }
        let Some(obj) = self.objects.get(&object_id) else {
            return;
        };
        if !Self::live_score_counts_as_unit_create(obj) {
            return;
        }
        let template = obj.identity.template_name.clone();
        let score_kind = super::super::super::score_kind_of(obj.get_template());
        let player_id = obj
            .owner_player_id
            .or_else(|| self.player_id_for_team(obj.team));
        if let Some(player_id) = player_id {
            if let Some(player) = self.roster.players.get_mut(&player_id) {
                player.statistics.record_built(&template, &score_kind);
            }
        }
    }

    pub(in super::super::super) fn record_structure_completion(&mut self, object_id: ObjectId) {
        if !self.should_track_player_stats() {
            return;
        }
        if !self.is_scoring_enabled() {
            return;
        }
        let Some(obj) = self.objects.get(&object_id) else {
            return;
        };
        if !Self::live_score_counts_as_building_create(obj) {
            return;
        }
        let template = obj.identity.template_name.clone();
        let score_kind = super::super::super::score_kind_of(obj.get_template());
        let player_id = obj
            .owner_player_id
            .or_else(|| self.player_id_for_team(obj.team));
        if let Some(player_id) = player_id {
            if let Some(player) = self.roster.players.get_mut(&player_id) {
                player.statistics.record_built(&template, &score_kind);
            }
        }
    }

    pub(in super::super::super) fn template_counts_as_unit(template: &ThingTemplate) -> bool {
        !template.is_kind_of(KindOf::Structure)
            && (template.is_kind_of(KindOf::Infantry)
                || template.is_kind_of(KindOf::Vehicle)
                || template.is_kind_of(KindOf::Aircraft))
    }

    pub(in super::super::super) fn should_skip_map_object_template(template_name: &str) -> bool {
        const ILLEGAL_TEMPLATE_NAMES: &[&str] = &[
            "EMPPulseBomb",
            "GLAAngryMobRockProjectileObject",
            "ClusterMinesBomb",
            "BlackNapalmFirestormSmall",
            "CabooseFullOfTerrorists",
            "GLAAngryMobMolotovCocktailProjectileObject",
            "Firestorm",
            "Avalanche",
            "InfernoTankShell",
            "ChinaArtilleryBarrageShell",
            "ChinaTankOverlordBattleBunker",
            "ChinaTankOverlordPropagandaTower",
            "ChinaTankOverlordGattlingCannon",
            "CINE",
            "GLAInfantryAngryMobNexus",
            "AircraftCarrier",
            "GermanMuseum",
            "Cin_",
            "Amb_",
            "Ambient",
            "GC_",
            "SpecialEffectsTrainCrashObject",
            "Scorch",
        ];

        ILLEGAL_TEMPLATE_NAMES.iter().any(|illegal| {
            template_name.starts_with(illegal)
                || template_name.ends_with(illegal)
                || template_name == *illegal
        })
    }

    pub(in super::super::super) fn should_spawn_fallback_template(template_name: &str) -> bool {
        if Self::should_skip_map_object_template(template_name) {
            return false;
        }

        let lower = template_name.to_ascii_lowercase();
        lower.contains("tech")
            || lower.contains("supply")
            || lower.contains("oil")
            || lower.contains("bunker")
            || lower.contains("guardtower")
            || lower.contains("tower")
            || lower.contains("commandcenter")
            || lower.contains("refinery")
            || lower.contains("crate")
    }

    pub(in super::super::super) fn build_template_from_asset_definition(
        template_name: &str,
    ) -> Option<ThingTemplate> {
        let manager = get_asset_manager()?;
        Self::build_template_from_asset_definition_with_assets(&manager, template_name)
    }

    pub(in super::super::super) fn build_template_from_asset_definition_with_assets(
        manager_arc: &std::sync::Mutex<crate::assets::AssetManager>,
        template_name: &str,
    ) -> Option<ThingTemplate> {
        let (definition, texture_hint) = {
            let manager = manager_arc.lock().ok()?;
            let definition = manager
                // Object name is the retail identity.  A model lookup can
                // select a different faction or ConditionState definition.
                .resolve_object_definition(template_name, None)
                .cloned()?;
            let texture_hint = manager.get_texture_for_object(template_name);
            (definition, texture_hint)
        };

        // Audio-only map objects (SoundAmbient, no model) are valid host
        // templates so create_object can start the looping 3D event.

        Self::build_template_from_object_definition_with_receiving(
            template_name,
            &definition,
            texture_hint.as_deref(),
            None,
            None,
        )
        .map_err(|error| log::warn!("Cannot admit object {template_name}: {error}"))
        .ok()
    }

    // Construct the host projection only inside its admitted content boundary.
    pub(crate) fn build_template_from_object_definition(
        template_name: &str,
        definition: &ObjectDefinition,
        texture_hint: Option<&str>,
    ) -> ThingTemplate {
        Self::build_template_from_object_definition_with_receiving(
            template_name,
            definition,
            texture_hint,
            None,
            None,
        )
        .expect("Compatibility production admission is infallible")
    }

    pub(crate) fn build_template_from_object_definition_with_receiving(
        template_name: &str,
        definition: &ObjectDefinition,
        texture_hint: Option<&str>,
        receiving: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> Result<ThingTemplate, String> {
        Self::build_template_from_object_definition_inner(
            template_name,
            definition,
            None,
            texture_hint,
            receiving,
            locomotors,
        )
    }

    pub(crate) fn build_template_from_object_definition_arc_with_receiving(
        template_name: &str,
        definition_arc: &std::sync::Arc<ObjectDefinition>,
        texture_hint: Option<&str>,
        receiving: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> Result<ThingTemplate, String> {
        Self::build_template_from_object_definition_inner(
            template_name,
            definition_arc.as_ref(),
            Some(definition_arc),
            texture_hint,
            receiving,
            locomotors,
        )
    }

    fn build_template_from_object_definition_inner(
        template_name: &str,
        definition: &ObjectDefinition,
        definition_arc: Option<&std::sync::Arc<ObjectDefinition>>,
        texture_hint: Option<&str>,
        receiving: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> Result<ThingTemplate, String> {
        let build = || -> Result<ThingTemplate, String> {
            let mut template = ThingTemplate::new(template_name);
            template.body.armor_definitions = Some(std::sync::Arc::new(
                generals_sim::armor::ArmorDefinitions::new(),
            ));
            template.modules.native_die_declarations = Some(
                crate::game_logic::native_die_definition::bind(&definition.behavior_modules)
                    .into_boxed_slice(),
            );
            apply_voice_events(&mut template, definition);
            bind_native_modules(&mut template, definition, definition_arc);
            apply_body_and_model(&mut template, definition);
            if let Some(content) = receiving {
                Self::apply_receiving_stealth_update_metadata(
                    &mut template,
                    template_name,
                    content,
                )?;
            } else {
                Self::apply_authored_stealth_update_metadata(&mut template, definition);
            }
            let rider_change_normal_locomotors =
                unambiguous_locomotors_for_set(definition, "SET_NORMAL");
            Self::apply_authored_dock_and_contain_modules(
                &mut template,
                definition,
                rider_change_normal_locomotors.as_deref(),
                locomotors,
            );
            bind_behavior_metadata(&mut template, definition, receiving);
            if let Some(texture) = texture_hint
                .or_else(|| definition.get_primary_texture())
                .and_then(asset_name)
            {
                template.draw.texture_name = Some(texture.to_owned());
            }

            let kind_of = definition
                .attribute("KindOf")
                .unwrap_or_default()
                .to_ascii_lowercase();
            apply_object_kinds(&mut template, definition, template_name, &kind_of);
            apply_rank_tables(&mut template, definition);
            apply_guard_and_cameo_fields(&mut template, definition);
            Self::apply_authored_veterancy_gain_create(&mut template, definition);
            Self::apply_authored_create_modules(&mut template, definition);
            apply_damage_fields(&mut template, definition);
            apply_vision_fields(&mut template, definition);
            apply_construction_fields(&mut template, definition, template_name)?;
            apply_weapon_sets(&mut template, definition);
            apply_locomotor_sets(
                &mut template,
                definition,
                rider_change_normal_locomotors.as_deref(),
            );
            apply_combat_kinds(&mut template, definition, &kind_of);
            crate::game_logic::host_move_ambient_audio::apply_authored_audio_events(
                &mut template,
                definition,
            );
            apply_production_prerequisites_from_definition(&mut template, definition, receiving)?;

            Ok(template)
        };
        if gamelogic::system::engine_stores::try_active_services().is_some() {
            build()
        } else {
            // Free/test admission: temporary WorldServices so weapon/NameKey
            // free-fns resolve without each caller wrapping.
            let services = gamelogic::system::engine_stores::new_world_services();
            gamelogic::system::engine_stores::with_world_services(&services, build)
        }
    }
}

fn asset_name(raw: &str) -> Option<&str> {
    let name = raw.trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case("none")).then_some(name)
}

fn apply_voice_events(template: &mut ThingTemplate, definition: &ObjectDefinition) {
    let sound = |key: &str| {
        definition
            .attribute(key)
            .and_then(|value| value.split_whitespace().next())
            .filter(|name| !name.eq_ignore_ascii_case("NoSound"))
            .map(str::to_owned)
    };
    template.audio.voice_defect = definition
        .attribute("VoiceDefect")
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("None"))
        .map(str::to_owned);
    template.audio.voice_fear = sound("VoiceFear");
    template.audio.sound_promoted = [
        "SoundPromotedVeteran",
        "SoundPromotedElite",
        "SoundPromotedHero",
    ]
    .map(sound);
}

fn death_rules<T>(
    definition: &ObjectDefinition,
    class: &str,
    decode: fn(&[(&str, &str)]) -> T,
) -> Vec<T> {
    definition
        .behavior_modules
        .iter()
        .filter(|module| module.class_name.eq_ignore_ascii_case(class))
        .map(|module| {
            let fields: Vec<_> = module
                .attributes
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect();
            decode(&fields)
        })
        .collect()
}

fn bind_native_modules(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
    definition_arc: Option<&std::sync::Arc<ObjectDefinition>>,
) {
    match crate::game_logic::native_lifecycle_definition::parse_native_lifecycle_definitions(
        &definition.behavior_modules,
    ) {
        Ok(definitions) => {
            template.modules.native_lifecycle_definitions = Some(definitions.into_boxed_slice())
        }
        Err(error) => template.modules.native_lifecycle_error = Some(error),
    }
    GameLogic::apply_authored_template_metadata_with_arc(template, definition, definition_arc);
    // This constructor consumes a complete definition, including an
    // intentional absence of Draw data; no template-name mesh is implied.
    if !template.has_authored_draw_modules() {
        if let Some(arc) = definition_arc {
            template.set_authored_draw_models_from_arc(arc);
        } else {
            template.set_authored_draw_models(
                definition.model_name.as_deref(),
                &definition.draw_modules,
            );
        }
    }
    template.vision.radar_upgrade_rules = Some(
        definition
            .behavior_modules
            .iter()
            .filter(|module| module.class_name.eq_ignore_ascii_case("RadarUpgrade"))
            .map(crate::game_logic::host_radar::RadarUpgradeRules::from_definition)
            .collect(),
    );
    template.vision.radar_extend_frames = definition
        .behavior_modules
        .iter()
        .find(|module| module.class_name.eq_ignore_ascii_case("RadarUpdate"))
        .map(|module| {
            module
                .attribute("RadarExtendTime")
                .and_then(|value| value.parse::<f32>().ok())
                .filter(|time| time.is_finite() && *time >= 0.0)
                .map(|milliseconds| (milliseconds * 30.0 / 1000.0) as u32)
                .unwrap_or(0)
        });
    template.destruction.authored_instant_death = Some(death_rules(
        definition,
        "InstantDeathBehavior",
        crate::game_logic::host_instant_death::instant_death_ini_from_behavior_attrs,
    ));
    template.destruction.authored_slow_death = Some(death_rules(
        definition,
        "SlowDeathBehavior",
        crate::game_logic::host_slow_death::slow_death_ini_from_behavior_attrs,
    ));
}

fn apply_body_and_model(template: &mut ThingTemplate, definition: &ObjectDefinition) {
    if !definition.display_name.is_empty() {
        template.display_name.clone_from(&definition.display_name);
    }
    if let Some(health) = definition.hit_points.filter(|value| *value > 0.0) {
        template.set_health(health);
    }
    GameLogic::apply_authored_body_definition(template, definition);
    if let Some(model) = definition.model_name.as_deref().and_then(asset_name) {
        template.set_model(model);
    }
    template.set_asset_scale(definition.scale);
}

fn bind_behavior_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
    receiving: Option<
        &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
    >,
) {
    GameLogic::apply_authored_parking_place_metadata(template, definition);
    GameLogic::apply_authored_flight_deck_metadata(template, definition);
    GameLogic::apply_authored_deploy_style_metadata(template, definition);
    GameLogic::apply_authored_slaved_update_metadata(template, definition);
    GameLogic::apply_authored_auto_acquire_metadata(template, definition);
    GameLogic::apply_authored_structure_death_metadata(template, definition);
    GameLogic::apply_authored_wave_guide_audio_metadata(template, definition);
    GameLogic::apply_authored_ai_interface_metadata(template, definition);

    GameLogic::apply_authored_supply_truck_metadata(template, definition);
    GameLogic::apply_authored_stealth_upgrade_metadata(template, definition);
    GameLogic::apply_authored_horde_and_visual_upgrade_metadata(template, definition);
    GameLogic::apply_authored_production_exit_metadata(template, definition);
    GameLogic::apply_authored_pilot_veterancy_metadata(template, definition);
    GameLogic::apply_authored_pilot_find_vehicle(template, definition);
    GameLogic::apply_authored_eject_pilot_die_metadata(template, definition);
    GameLogic::apply_authored_rebuild_hole_expose_die_metadata(template, definition);
    GameLogic::apply_authored_hack_internet_metadata(template, definition);
    GameLogic::apply_authored_special_power_module_metadata(template, definition, receiving);
    GameLogic::apply_authored_hacker_disable_building_metadata(template, definition, receiving);
    GameLogic::apply_authored_charge_plant_metadata(template, definition);
    GameLogic::apply_authored_special_ability_trigger_sound(template, definition);

    GameLogic::apply_authored_overcharge_metadata(template, definition);
    GameLogic::apply_authored_power_plant_update_metadata(template, definition);
    GameLogic::apply_authored_temporary_weapon_behavior_metadata(template, definition);
    GameLogic::apply_authored_physics_behavior_metadata(template, definition);
    GameLogic::apply_authored_geometry(template, definition);
}

fn apply_object_kinds(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
    template_name: &str,
    kind_of: &str,
) {
    let lower = template_name.to_ascii_lowercase();
    // Only exact tokens make an object harvestable. A SupplyTruck remains a collector.
    let is_resource = kind_of
        .split(|ch: char| ch.is_ascii_whitespace() || matches!(ch, ',' | '|'))
        .any(|token| matches!(token, "supply_source" | "resource" | "harvestable"));
    GameLogic::apply_authored_semantic_kind_bits(template, kind_of);
    let is_structure = template.is_kind_of(KindOf::Structure);

    // Capture is not a generic structure/infantry feature.  Preserve the
    // exact KindOf and Behavior-module inputs that C++ ActionManager uses
    // so physical RMB classification and authority never need a template
    // name fallback.
    GameLogic::apply_authored_capture_metadata(template, kind_of, definition);

    if is_resource {
        template
            .add_kind_of(KindOf::Resource)
            .add_kind_of(KindOf::Harvestable);
    }
    // The dock module, not a spelling convention, identifies a drop-off
    // building.  This also lets preferred-dock selection recognize retail
    // faction variants whose template name is not a host bootstrap name.
    if template.docking.dock_kind == crate::game_logic::DockKind::SupplyCenter {
        template.add_kind_of(KindOf::SupplyCenter);
    }
    if kind_of.contains("selectable") || is_structure {
        template.add_kind_of(KindOf::Selectable);
    }
    if kind_of.contains("powered") {
        template.add_kind_of(KindOf::Powered);
    }
    if kind_of.contains("ignored_in_gui") || kind_of.contains("ignoredingui") {
        template.add_kind_of(KindOf::IgnoredInGui);
    }
    GameLogic::add_faction_structure_kind_bits(template, kind_of);

    if lower.contains("commandcenter") {
        template
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::CommandCenter);
    }
    // Faction drop-off buildings only — not map SupplyDock/SupplyPile sources.
    if is_structure
        && !is_resource
        && (lower.contains("supplycenter")
            || lower.contains("supplystash")
            || lower.contains("supplydropzone"))
    {
        template.add_kind_of(KindOf::SupplyCenter);
    }

    // Synthetic definitions may use the old bootstrap estimate, but an
    // actual Body's zero/small maximum must survive all later binding.
    if template.body.body_kind.is_none() && template.body.max_health <= 1.0 {
        template.set_health(if is_structure { 1200.0 } else { 250.0 });
    }
}

fn numeric<T: std::str::FromStr>(definition: &ObjectDefinition, key: &str) -> Option<T> {
    definition.attribute(key)?.trim().parse().ok()
}

fn enabled(value: &str) -> bool {
    let value = value.trim();
    value == "1" || value.eq_ignore_ascii_case("yes") || value.eq_ignore_ascii_case("true")
}

fn apply_rank_tables(template: &mut ThingTemplate, definition: &ObjectDefinition) {
    use crate::game_logic::host_rank_ui::USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL as USE_EXP;
    let ranks = |key: &str| {
        definition
            .attribute(key)
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|s| s.parse::<f32>().ok())
    };
    let mut values = ranks("ExperienceValue");
    if let Some(first) = values.next() {
        template.veterancy.experience_value = first;
        template.veterancy.experience_values = [
            first,
            values.next().unwrap_or(first),
            values.next().unwrap_or(first),
            values.next().unwrap_or(first),
        ];
    }
    if let Some(raw) = definition.attribute("SkillPointValue") {
        let mut tokens = raw.split_whitespace();
        template.veterancy.skill_point_values = std::array::from_fn(|_| {
            tokens
                .next()
                .and_then(|token| token.parse().ok())
                .unwrap_or(USE_EXP)
        });
    }
    // An optional regular rank precedes the three promotion thresholds.
    let mut req = ranks("ExperienceRequired");
    if let (Some(a), Some(b), Some(c)) = (req.next(), req.next(), req.next()) {
        template.veterancy.veterancy_xp_thresholds = req.next().map_or([a, b, c], |d| [b, c, d]);
    }
    if let Some(raw) = definition.attribute("IsTrainable") {
        template.veterancy.is_trainable = enabled(raw);
    }
}

fn apply_guard_and_cameo_fields(template: &mut ThingTemplate, definition: &ObjectDefinition) {
    if let Some(raw) = definition.attribute("EnterGuard") {
        template.ai.enter_guard = enabled(raw);
    }
    if let Some(raw) = definition.attribute("HijackGuard") {
        template.ai.hijack_guard = enabled(raw);
    }
    let keys = [
        "UpgradeCameo1",
        "UpgradeCameo2",
        "UpgradeCameo3",
        "UpgradeCameo4",
        "UpgradeCameo5",
    ];
    for (i, key) in keys.into_iter().enumerate() {
        if let Some(name) = definition
            .attribute(key)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            std::sync::Arc::make_mut(&mut template.construction.upgrade_cameo_names)[i] =
                name.to_owned();
        }
    }
}

fn apply_damage_fields(template: &mut ThingTemplate, definition: &ObjectDefinition) {
    if let Some(armor) = numeric(definition, "Armor") {
        template.body.armor = armor;
    }
    template.body.armor_sets = definition
        .armor_sets
        .iter()
        .map(|set| {
            let mut conditions = 0u8;
            for token in &set.conditions {
                if let Some(bit) = generals_sim::armor::armor_set_condition_bit(token) {
                    conditions |= bit;
                }
            }
            crate::game_logic::HostArmorSet {
                conditions,
                armor: set.armor.clone(),
                damage_fx: set.damage_fx.clone(),
            }
        })
        .collect();
    if let Some(cap) = definition.subdual_damage_cap.filter(|cap| cap.is_finite()) {
        template.body.subdual_damage_cap = cap.max(0.0);
    }
    if let Some(rate) = definition.subdual_heal_rate_frames {
        template.body.subdual_heal_rate_frames = rate;
    }
    if let Some(amount) = definition
        .subdual_heal_amount
        .filter(|amount| amount.is_finite())
    {
        template.body.subdual_heal_amount = amount.max(0.0);
    }
}

fn apply_vision_fields(template: &mut ThingTemplate, definition: &ObjectDefinition) {
    // Zero and omitted ranges differ. A reveal range never substitutes for vision.
    let range = |key| numeric::<f32>(definition, key).filter(|v| v.is_finite());
    let vision = &mut template.vision;
    if let Some(value) = range("VisionRange") {
        vision.sight_range = value;
    }
    if let Some(value) = range("ShroudClearingRange") {
        vision.shroud_clearing_range = value;
    }
    if let Some(value) = range("ShroudRevealToAllRange") {
        vision.shroud_reveal_to_all_range = value;
    }
    if let Some(priority) = definition.attribute("RadarPriority") {
        vision.radar_priority = ["NOT_ON_RADAR", "STRUCTURE", "UNIT", "LOCAL_UNIT_ONLY"]
            .iter()
            .position(|key| priority.trim().eq_ignore_ascii_case(key))
            .map_or(0, |i| (i + 1) as u8);
    }
    if let Some(level) = numeric(definition, "CrusherLevel") {
        template.physics.crusher_level = level;
    }
    if let Some(level) = numeric(definition, "CrushableLevel") {
        template.physics.crushable_level = level;
    }
}

fn apply_construction_fields(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
    name: &str,
) -> Result<(), String> {
    let costs = &mut template.construction;
    if let Some(cost) = numeric::<u32>(definition, "BuildCost").filter(|value| *value > 0) {
        costs.build_cost.supplies = cost;
    }
    if let Some(threat) = numeric(definition, "ThreatValue") {
        costs.threat_value = threat;
    }
    // Zero selects the standard BuildCost × SellPercentage calculation.
    if let Some(raw) = definition.attribute("RefundValue") {
        costs.refund_value = raw.trim().parse::<u16>().map_err(|_|format!(
            "Object INI RefundValue for '{name}' must be an unsigned short (0..=65535), got {raw:?}"))?;
    }
    if let Some(time) =
        numeric::<f32>(definition, "BuildTime").filter(|v| v.is_finite() && *v > 0.0)
    {
        costs.build_time = time;
    }
    Ok(())
}

fn apply_weapon_sets(template: &mut ThingTemplate, definition: &ObjectDefinition) {
    // C++ `Weapon = ...` lives inside an outer WeaponSet block.  Resolve
    // only its no-flag row for normal combat; a conditional row must not
    // overwrite PRIMARY just because it appeared later in the INI.
    let has_base_weapon_set = definition
        .weapon_sets
        .iter()
        .any(|set| set.is_unconditional());
    if let Some(wname) = definition.base_weapon_name(0) {
        template.set_primary_weapon_name(wname);
    } else if has_base_weapon_set {
        template.set_primary_weapon_none();
    }

    // Secondary and tertiary names come from the same selected no-flag
    // WeaponSet.  No raw-attribute scan is allowed here because it loses
    // both the slot and the condition owning a repeated `Weapon` field.
    if let Some(wname) = definition.base_weapon_name(1) {
        template.set_secondary_weapon_name(wname);
    }
    if let Some(wname) = definition.base_weapon_name(2) {
        template.set_tertiary_weapon_name(wname);
    }

    // Bounded C++ `USES_MINE_CLEARING_WEAPONSET` support: retain only an
    // exact single-condition MINE_CLEARING_DETAIL primary.  It remains a
    // separate object weapon instance until the parsed button arms it.
    if let Some(wname) = definition.mine_clearing_primary_weapon_name() {
        template.set_mine_clearing_primary_weapon_name(wname);
    }

    if let Some(row) = definition
        .weapon_sets
        .iter()
        .find(|row| row.is_exact_mine_clearing_detail())
    {
        template.weapons.mine_weapon_set_names = Some([
            row.primary_weapon.clone(),
            row.secondary_weapon.clone(),
            row.tertiary_weapon.clone(),
        ]);
        template.weapons.mine_weapon_set_shared = row.attributes.iter().any(|(key, value)| {
            (key.eq_ignore_ascii_case("WeaponLockSharedAcrossSets")
                || key.eq_ignore_ascii_case("ShareWeaponLock"))
                && enabled(value)
        });
    }
    GameLogic::apply_authored_weapon_set_create_policy(template, definition);
}

fn apply_locomotor_sets(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
    rider_change_normal_locomotors: Option<&[String]>,
) {
    // C++ AIUpdateInterface constructs its first set with SET_NORMAL.
    // The raw attribute map only retains the final row and cannot select it.
    use crate::game_logic::host_upgrade_module::{
        AuthoredLocomotorSet, HostLocomotorSetKind, locomotor_set_kind_from_token,
    };
    let sets: Vec<_> = definition
        .locomotor_sets
        .iter()
        .filter_map(|row| {
            let kind = locomotor_set_kind_from_token(&row.set_name)?;
            Some(AuthoredLocomotorSet {
                kind,
                members: row
                    .locomotor_names
                    .iter()
                    .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("None"))
                    .cloned()
                    .collect(),
            })
        })
        .collect();
    let normal = sets
        .iter()
        .find(|row| row.kind == HostLocomotorSetKind::Normal);
    let names = if definition_has_rider_change_contain(definition) {
        rider_change_normal_locomotors.unwrap_or(&[])
    } else {
        normal.map(|row| row.members.as_slice()).unwrap_or(&[])
    };
    template.locomotion.locomotor_name = names.first().cloned();
    template.locomotion.locomotor_set_names = names.to_vec();
    template.locomotion.authored_locomotor_sets = Some(sets);
}

fn apply_combat_kinds(template: &mut ThingTemplate, definition: &ObjectDefinition, kind_of: &str) {
    let object_type = definition.object_type.to_ascii_lowercase();
    for (name, kind) in [
        ("infantry", KindOf::Infantry),
        ("vehicle", KindOf::Vehicle),
        ("aircraft", KindOf::Aircraft),
    ] {
        if object_type.contains(name) || kind_of.contains(name) {
            template
                .add_kind_of(kind)
                .add_kind_of(KindOf::Attackable)
                .add_kind_of(KindOf::Selectable);
        }
    }
}
