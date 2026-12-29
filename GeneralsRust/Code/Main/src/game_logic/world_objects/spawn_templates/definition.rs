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

        Some(Self::build_template_from_object_definition(
            template_name,
            &definition,
            texture_hint.as_deref(),
        ))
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
            template.audio.voice_defect = definition
                .attributes
                .iter()
                .find_map(|(key, value)| {
                    key.eq_ignore_ascii_case("VoiceDefect")
                        .then_some(value.as_str())
                })
                .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("None"))
                .map(str::to_owned);
            template.audio.voice_fear = definition
                .attributes
                .iter()
                .find_map(|(key, value)| {
                    key.eq_ignore_ascii_case("VoiceFear")
                        .then_some(value.as_str())
                })
                .and_then(|value| value.split_whitespace().next())
                .filter(|name| !name.eq_ignore_ascii_case("NoSound"))
                .map(str::to_owned);
            template.audio.sound_promoted = [
                "SoundPromotedVeteran",
                "SoundPromotedElite",
                "SoundPromotedHero",
            ]
            .map(|slot| {
                definition
                    .attributes
                    .iter()
                    .find_map(|(key, value)| key.eq_ignore_ascii_case(slot).then_some(value.as_str()))
                    .and_then(|value| value.split_whitespace().next())
                    .filter(|name| !name.eq_ignore_ascii_case("NoSound") && !name.is_empty())
                    .map(str::to_owned)
            });
            match crate::game_logic::native_lifecycle_definition::parse_native_lifecycle_definitions(
                &definition.behavior_modules,
            ) {
                Ok(definitions) => {
                    template.modules.native_lifecycle_definitions = Some(definitions.into_boxed_slice())
                }
                Err(error) => template.modules.native_lifecycle_error = Some(error),
            }
            Self::apply_authored_template_metadata_with_arc(
                &mut template,
                definition,
                definition_arc,
            );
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
            template.destruction.authored_instant_death = Some(
                definition
                    .behavior_modules
                    .iter()
                    .filter(|module| {
                        module
                            .class_name
                            .eq_ignore_ascii_case("InstantDeathBehavior")
                    })
                    .map(|module| {
                        let attributes: Vec<_> = module
                            .attributes
                            .iter()
                            .map(|(key, value)| (key.as_str(), value.as_str()))
                            .collect();
                        crate::game_logic::host_instant_death::instant_death_ini_from_behavior_attrs(
                            &attributes,
                        )
                    })
                    .collect(),
            );
            template.destruction.authored_slow_death = Some(
                definition
                    .behavior_modules
                    .iter()
                    .filter(|module| module.class_name.eq_ignore_ascii_case("SlowDeathBehavior"))
                    .map(|module| {
                        let attributes: Vec<_> = module
                            .attributes
                            .iter()
                            .map(|(key, value)| (key.as_str(), value.as_str()))
                            .collect();
                        crate::game_logic::host_slow_death::slow_death_ini_from_behavior_attrs(
                            &attributes,
                        )
                    })
                    .collect(),
            );
            let lower = template_name.to_ascii_lowercase();
            let kind_of = Self::object_definition_attr(definition, "kindof")
                .unwrap_or_default()
                .to_ascii_lowercase();

            if !definition.display_name.is_empty() {
                template.display_name = definition.display_name.clone();
            }

            if let Some(hit_points) = definition.hit_points {
                if hit_points > 0.0 {
                    template.set_health(hit_points);
                }
            }

            Self::apply_authored_body_definition(&mut template, definition);

            if let Some(model_name) = definition.model_name.as_deref() {
                let model_name = model_name.trim();
                if !model_name.is_empty() && !model_name.eq_ignore_ascii_case("none") {
                    // Retain the exact authored basename.  The WGPU collection
                    // path resolves it against archives and skips a genuine miss;
                    // it must not draw a guessed damage/snow/faction variant.
                    template.set_model(model_name);
                }
            }

            // C++ Drawable initializes instance scale from
            // ThingTemplate::getAssetScale().  Preserve the authored Object INI
            // value on the host template so snapshots and rendering never need a
            // template-name scale fallback.
            template.set_asset_scale(definition.scale);
            if let Some(content) = receiving {
                Self::apply_receiving_stealth_update_metadata(&mut template, template_name, content)?;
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
            Self::apply_authored_parking_place_metadata(&mut template, definition);
            Self::apply_authored_flight_deck_metadata(&mut template, definition);
            Self::apply_authored_deploy_style_metadata(&mut template, definition);
            Self::apply_authored_slaved_update_metadata(&mut template, definition);
            Self::apply_authored_auto_acquire_metadata(&mut template, definition);
            Self::apply_authored_structure_death_metadata(&mut template, definition);
            Self::apply_authored_wave_guide_audio_metadata(&mut template, definition);
            Self::apply_authored_ai_interface_metadata(&mut template, definition);

            Self::apply_authored_supply_truck_metadata(&mut template, definition);
            Self::apply_authored_stealth_upgrade_metadata(&mut template, definition);
            Self::apply_authored_horde_and_visual_upgrade_metadata(&mut template, definition);
            Self::apply_authored_production_exit_metadata(&mut template, definition);
            Self::apply_authored_pilot_veterancy_metadata(&mut template, definition);
            Self::apply_authored_pilot_find_vehicle(&mut template, definition);
            Self::apply_authored_eject_pilot_die_metadata(&mut template, definition);
            Self::apply_authored_rebuild_hole_expose_die_metadata(&mut template, definition);
            Self::apply_authored_hack_internet_metadata(&mut template, definition);
            Self::apply_authored_special_power_module_metadata(&mut template, definition, receiving);
            Self::apply_authored_hacker_disable_building_metadata(&mut template, definition, receiving);
            Self::apply_authored_charge_plant_metadata(&mut template, definition);
            Self::apply_authored_special_ability_trigger_sound(&mut template, definition);

            Self::apply_authored_overcharge_metadata(&mut template, definition);
            Self::apply_authored_power_plant_update_metadata(&mut template, definition);
            Self::apply_authored_temporary_weapon_behavior_metadata(&mut template, definition);
            Self::apply_authored_physics_behavior_metadata(&mut template, definition);
            Self::apply_authored_geometry(&mut template, definition);
            let primary_texture = texture_hint.or_else(|| definition.get_primary_texture());
            if let Some(texture_name) = primary_texture {
                let texture_name = texture_name.trim();
                if !texture_name.is_empty() && !texture_name.eq_ignore_ascii_case("none") {
                    template.draw.texture_name = Some(texture_name.to_string());
                }
            }

            // Retail SupplyDock/SupplyPile carry SUPPLY_SOURCE (not "resource")
            // KindOf bits.  These are exact token comparisons: `HARVESTER`
            // denotes a collector unit and a template basename containing
            // "Supply" must never turn either object into a supply source.
            let has_kind = |token: &str| {
                kind_of
                    .split(|character: char| {
                        character.is_ascii_whitespace() || matches!(character, ',' | '|')
                    })
                    .any(|candidate| candidate.eq_ignore_ascii_case(token))
            };
            let is_supply_source = has_kind("supply_source");
            // Resource/Harvestable are existing host bridge kinds.  They remain
            // valid only when explicitly authored as a token; the retail
            // SUPPLY_SOURCE capability feeds both so the frozen Gather path does
            // not need a second template-name rule.
            let is_resource = is_supply_source || has_kind("resource") || has_kind("harvestable");
            // An authored Object INI is authoritative for object classification.
            // `should_spawn_fallback_template` is only a policy for unresolved map
            // objects; applying its broad name filter here turned movable retail
            // objects such as ChinaVehicleSupplyTruck into static structures just
            // because their names contain "supply".
            Self::apply_authored_semantic_kind_bits(&mut template, &kind_of);
            let is_structure = template.is_kind_of(KindOf::Structure);

            // Capture is not a generic structure/infantry feature.  Preserve the
            // exact KindOf and Behavior-module inputs that C++ ActionManager uses
            // so physical RMB classification and authority never need a template
            // name fallback.
            Self::apply_authored_capture_metadata(&mut template, &kind_of, definition);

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
            Self::add_faction_structure_kind_bits(&mut template, &kind_of);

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
                    || lower.contains("supplydropzone")
                    || lower == "supplycenter")
            {
                template.add_kind_of(KindOf::SupplyCenter);
            }

            // Synthetic definitions may use the old bootstrap estimate, but an
            // actual Body's zero/small maximum must survive all later binding.
            if template.body.body_kind.is_none() && template.body.max_health <= 1.0 {
                template.set_health(if is_structure { 1200.0 } else { 250.0 });
            }

            // C++ ThingTemplate ctor zeros m_experienceValues[LEVEL_COUNT].
            // Parse ExperienceValue only when authored — do not invent 50/100.
            if let Some(xp) = Self::object_definition_attr(definition, "experiencevalue") {
                let vals: Vec<f32> = xp
                    .split_whitespace()
                    .filter_map(|s| s.parse::<f32>().ok())
                    .collect();
                if !vals.is_empty() {
                    template.veterancy.experience_value = vals[0];
                    let mut table = [vals[0]; 4];
                    for (i, v) in vals.iter().take(4).enumerate() {
                        table[i] = *v;
                    }
                    template.veterancy.experience_values = table;
                }
            }

            if let Some(sp) = Self::object_definition_attr(definition, "skillpointvalue") {
                use crate::game_logic::host_rank_ui::USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL;
                let mut table = [USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL; 4];
                for (i, tok) in sp.split_whitespace().take(4).enumerate() {
                    if tok.eq_ignore_ascii_case("USE_EXP_VALUE") || tok == "-999" {
                        table[i] = USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL;
                    } else if let Ok(v) = tok.parse::<i32>() {
                        table[i] = v;
                    }
                }
                template.veterancy.skill_point_values = table;
            }

            if let Some(req) = Self::object_definition_attr(definition, "experiencerequired") {
                let vals: Vec<f32> = req
                    .split_whitespace()
                    .filter_map(|s| s.parse::<f32>().ok())
                    .collect();
                // C++ list is [Regular, Veteran, Elite, Heroic]; host thresholds
                // are [Veteran, Elite, Heroic].
                if vals.len() >= 4 {
                    template.veterancy.veterancy_xp_thresholds = [vals[1], vals[2], vals[3]];
                } else if vals.len() == 3 {
                    template.veterancy.veterancy_xp_thresholds = [vals[0], vals[1], vals[2]];
                }
            }

            if let Some(trainable) = Self::object_definition_attr(definition, "istrainable") {
                template.veterancy.is_trainable = matches!(
                    trainable.trim().to_ascii_lowercase().as_str(),
                    "yes" | "true" | "1"
                );
            }

            if let Some(enter_guard) = Self::object_definition_attr(definition, "enterguard") {
                template.ai.enter_guard = matches!(
                    enter_guard.trim().to_ascii_lowercase().as_str(),
                    "yes" | "true" | "1"
                );
            }
            if let Some(hijack_guard) = Self::object_definition_attr(definition, "hijackguard") {
                template.ai.hijack_guard = matches!(
                    hijack_guard.trim().to_ascii_lowercase().as_str(),
                    "yes" | "true" | "1"
                );
            }

            // C++ ThingTemplate.cpp:151-155 UpgradeCameo1..5 → m_upgradeCameoUpgradeNames.
            for (i, key) in [
                "upgradecameo1",
                "upgradecameo2",
                "upgradecameo3",
                "upgradecameo4",
                "upgradecameo5",
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(name) = Self::object_definition_attr(definition, key) {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        std::sync::Arc::make_mut(&mut template.construction.upgrade_cameo_names)[i] = trimmed.to_string();
                    }
                }
            }

            Self::apply_authored_veterancy_gain_create(&mut template, definition);
            Self::apply_authored_create_modules(&mut template, definition);

            // C++ parity: parse Armor from INI (default 0).
            if let Some(armor_val) = Self::object_definition_attr(definition, "armor")
                .and_then(|s| s.trim().parse::<f32>().ok())
            {
                template.body.armor = armor_val;
            }

            template.body.armor_sets = definition
                .armor_sets
                .iter()
                .map(|set| {
                    let mut conditions = 0u8;
                    for token in &set.conditions {
                        if let Some(bit) =
                            generals_sim::armor::armor_set_condition_bit(token)
                        {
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

            // C++ ThingTemplate.cpp:100 INI::parseReal VisionRange. 0 is authored.
            if let Some(sight) = Self::object_definition_attr(definition, "visionrange")
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
            {
                template.vision.sight_range = sight;
            }

            // C++ Object.cpp doShroudReveal uses getShroudClearingRange, not VisionRange.
            if let Some(scr) = Self::object_definition_attr(definition, "shroudclearingrange")
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
            {
                template.vision.shroud_clearing_range = scr;
            }

            if let Some(r) = Self::object_definition_attr(definition, "shroudrevealtoallrange")
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
            {
                template.vision.shroud_reveal_to_all_range = r;
            }

            if let Some(raw) = Self::object_definition_attr(definition, "radarpriority") {
                template.vision.radar_priority = match raw.trim().to_ascii_uppercase().as_str() {
                    "NOT_ON_RADAR" => 1,
                    "STRUCTURE" => 2,
                    "UNIT" => 3,
                    "LOCAL_UNIT_ONLY" => 4,
                    _ => 0,
                };
            }

            // C++ ThingTemplate.cpp:226-227 INI::parseUnsignedByte CrusherLevel/CrushableLevel.
            // 0 is authored (cannot crush / most crushable); do not treat as missing.
            if let Some(level) = Self::object_definition_attr(definition, "crusherlevel")
                .and_then(|s| s.trim().parse::<u8>().ok())
            {
                template.physics.crusher_level = level;
            }
            if let Some(level) = Self::object_definition_attr(definition, "crushablelevel")
                .and_then(|s| s.trim().parse::<u8>().ok())
            {
                template.physics.crushable_level = level;
            }

            // C++ parity: parse BuildCost from INI.
            if let Some(cost) = Self::object_definition_attr(definition, "buildcost")
                .and_then(|s| s.trim().parse::<u32>().ok())
                .filter(|&v| v > 0)
            {
                template.construction.build_cost.supplies = cost;
            }

            // C++ ThingTemplate.cpp:223 INI::parseUnsignedShort ThreatValue.
            // 0 is authored (Object::addThreat stamps getThreatValue as-is).
            if let Some(threat) = Self::object_definition_attr(definition, "threatvalue")
                .and_then(|s| s.trim().parse::<u16>().ok())
            {
                template.construction.threat_value = threat;
            }

            // C++ ThingTemplate parses `RefundValue` as an unsigned short.  Zero
            // is not missing data: it explicitly retains the normal
            // BuildCost × SellPercentage refund calculation.
            if let Some(refund_value) = Self::object_definition_attr(definition, "refundvalue") {
                template.construction.refund_value = refund_value.trim().parse::<u16>().unwrap_or_else(|_| {
                    panic!(
                        "Object INI RefundValue for '{}' must be an unsigned short (0..=65535), got {:?}",
                        template_name, refund_value
                    )
                });
            }

            // C++ Object INI BuildTime is expressed in logic seconds.  Preserve
            // the authored value instead of letting catalogue-seeded units use
            // ThingTemplate's one-second constructor default.
            if let Some(build_time) = Self::object_definition_attr(definition, "buildtime")
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|value| value.is_finite() && *value > 0.0)
            {
                template.construction.build_time = build_time;
            }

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
                        && matches!(
                            value.trim().to_ascii_lowercase().as_str(),
                            "yes" | "true" | "1"
                        )
                });
            }
            Self::apply_authored_weapon_set_create_policy(&mut template, definition);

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
                rider_change_normal_locomotors.as_deref().unwrap_or(&[])
            } else {
                normal.map(|row| row.members.as_slice()).unwrap_or(&[])
            };
            template.locomotion.locomotor_name = names.first().cloned();
            template.locomotion.locomotor_set_names = names.to_vec();
            template.locomotion.authored_locomotor_sets = Some(sets);

            // Combat unit KindOf from object type / kindof string so store weapons can attach.
            let otype = definition.object_type.to_ascii_lowercase();
            if otype.contains("infantry") || kind_of.contains("infantry") {
                template
                    .add_kind_of(KindOf::Infantry)
                    .add_kind_of(KindOf::Attackable)
                    .add_kind_of(KindOf::Selectable);
            }
            if otype.contains("vehicle") || kind_of.contains("vehicle") {
                template
                    .add_kind_of(KindOf::Vehicle)
                    .add_kind_of(KindOf::Attackable)
                    .add_kind_of(KindOf::Selectable);
            }
            if otype.contains("aircraft") || kind_of.contains("aircraft") {
                template
                    .add_kind_of(KindOf::Aircraft)
                    .add_kind_of(KindOf::Attackable)
                    .add_kind_of(KindOf::Selectable);
            }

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
