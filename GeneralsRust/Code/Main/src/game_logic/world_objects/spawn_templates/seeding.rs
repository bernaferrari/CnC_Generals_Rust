//! Retail Object INI seeding and template/model lookup helpers.
use super::*;
use generals_sim::weapon::WeaponCatalog;
use crate::game_logic::projectile_definitions::ProjectileDefinitions;

#[cfg(test)]
#[path = "structure_topple_admission_tests.rs"]
mod structure_topple_admission_tests;

impl GameLogic {
    /// C++ ThingFactory::reset removes map overrides. Derived projectile data
    /// follows that same receiving source, never a second cached baseline.
    pub(in crate::game_logic) fn restore_projectile_definition_base(
        &mut self,
    ) -> Result<(), String> {
        let candidate = if let Some(definitions) = self.definitions.object_content.receiving_object_definitions.as_ref() {
            crate::game_logic::projectile_definitions::ProjectileDefinitions::from_effective_definitions(definitions.rows().map(|row|(row.name.as_str(),row.as_ref())),self.rules.combat_rules.physics_definitions.base.gravity)?
        } else {
            self.rules.combat_rules.projectile_definitions
                .with_physics_gravity(self.rules.combat_rules.physics_definitions.base.gravity)?
        }.with_locomotors(self.rules.combat_rules.locomotor_definitions.receiving());
        self.rules.combat_rules.projectile_definitions = candidate;
        Ok(())
    }
    /// Admit the actual companion stream once into a detached receiving owner.
    /// None is explicit programmatic compatibility; Some(empty) remains authority.
    pub(in crate::game_logic) fn apply_receiving_module_overrides(
        &mut self,
        sources: &[String],
    ) -> Result<(), game_engine::common::thing::module_factory::ReceivingModuleError> {
        if self.definitions.object_content.receiving_module_content.is_none() {
            return Ok(());
        }
        let has_override_text = sources.iter().any(|source| !source.trim().is_empty());
        if !has_override_text && !self.definitions.object_content.receiving_map_overrides_applied {
            return Ok(());
        }
        // Materialize the immutable baseline snapshot lazily right before map
        // overrides can diverge `self.templates`.
        let baseline_arc = match self.definitions.object_content.receiving_template_baseline.as_ref() {
            Some(crate::game_logic::game_logic::host::ReceivingTemplateBaseline::Snapshot(arc)) => {
                std::sync::Arc::clone(arc)
            }
            Some(crate::game_logic::game_logic::host::ReceivingTemplateBaseline::MatchesLive) => {
                let arc = std::sync::Arc::new(self.definitions.templates.clone());
                self.definitions.object_content.receiving_template_baseline = Some(
                    crate::game_logic::game_logic::host::ReceivingTemplateBaseline::Snapshot(
                        std::sync::Arc::clone(&arc),
                    ),
                );
                arc
            }
            None => return Err("Receiving typed content has no accepted host template baseline".into()),
        };
        let Some(live) = self.definitions.object_content.receiving_module_content.as_mut() else {
            return Ok(());
        };
        let projections = self
            .definitions.object_content.receiving_object_definitions
            .as_ref()
            .ok_or("Receiving typed content has no matching host Object definitions")?;
        let baseline = baseline_arc.as_ref();
        let locomotors = self.rules.combat_rules.locomotor_definitions.receiving();
        let gravity = self.rules.combat_rules.physics_definitions.effective.gravity;
        let (projection_candidate, projectile_candidate) =
            live.apply_map_overrides(sources, |candidate| {
                let projection_candidate = projections.map_override_draft(sources)?;
                let mut templates = baseline.clone();
                Self::refresh_receiving_host_definition_templates(
                    &mut templates,
                    &projection_candidate,
                    candidate,
                    locomotors,
                )?;
                Self::bind_receiving_production_templates(&mut templates, candidate)?;
                let projectile_candidate = ProjectileDefinitions::from_effective_definitions(
                    projection_candidate.rows().map(|row| (row.name.as_str(), row.as_ref())),
                    gravity,
                )?
                .with_locomotors(locomotors);
                Ok((projection_candidate, projectile_candidate))
            })?;
        // The accepted typed handles now belong to the original receiving
        // catalog. Host templates retain those identities during live rebinding.
        let mut templates = baseline.clone();
        Self::refresh_receiving_host_definition_templates(
            &mut templates,
            &projection_candidate,
            live,
            locomotors,
        )?;
        Self::bind_receiving_production_templates(&mut templates, live)?;
        self.definitions.object_content.receiving_object_definitions = Some(projection_candidate);
        self.rules.combat_rules.projectile_definitions = projectile_candidate;
        self.definitions.templates = templates;
        self.definitions.object_content.receiving_map_overrides_applied = has_override_text;
        self.invalidate_build_facility_template_names_cache();
        self.refresh_receiving_client_templates();
        Ok(())
    }

    /// Existing host behavior kernels consume projections from this exact owner.
    /// New map-only names are admitted too, before the factory can create them.
    fn refresh_receiving_host_definition_templates(
        templates: &mut HashMap<String, ThingTemplate>,
        definitions: &crate::assets::ReceivingObjectDefinitions,
        receiving: &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> Result<(), String> {
        for definition in definitions.rows() {
            let name = definition.name.as_str();
            if let Some(template) = templates.get_mut(name) {
                Self::apply_object_definition_create_overrides_with_receiving_arc(
                    template,
                    definition.as_ref(),
                    Some(definition),
                    Some(receiving),
                    locomotors,
                )?;
                template.modules.receiving_object_definition = Some(std::sync::Arc::clone(definition));
            } else {
                let mut template = Self::build_template_from_object_definition_arc_with_receiving(
                    name,
                    definition,
                    definition.get_primary_texture(),
                    Some(receiving),
                    locomotors,
                )?;
                template.modules.receiving_object_definition = Some(std::sync::Arc::clone(definition));
                templates.insert(name.to_owned(), template);
            }
        }
        Ok(())
    }
    pub(in crate::game_logic) fn bind_receiving_production_templates(
        templates: &mut HashMap<String, ThingTemplate>,
        content: &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
    ) -> Result<(), String> {
        for (name, template) in templates {
            if let Some(plan) = content.admitted_template(name) {
                template.bind_receiving_template_facts(&plan, content)?;
            } else if template.modules.receiving_object_definition.is_some() {
                return Err(format!(
                    "Authored host production template '{name}' has no originating definition"
                ));
            }
        }
        Ok(())
    }

    /// Observations are immutable capabilities from this catalog's exact version.
    /// No legacy ThingFactory lookup, raw source replay or fresh Arc allocation.
    pub(in crate::game_logic) fn refresh_receiving_client_templates(&mut self) {
        let Some(content) = self.definitions.object_content.receiving_module_content.as_ref() else {
            return;
        };
        for (name, template) in &mut self.definitions.templates {
            let source_name = template
                .modules.receiving_object_definition
                .as_ref()
                .map_or(name.as_str(), |definition| definition.name.as_str());
            template.draw.receiving_client_template = content
                .admitted_template(source_name)
                .map(crate::game_logic::thing::ReceivingClientTemplate::new);
            if template.modules.receiving_object_definition.is_some() {
                let mut uncond = 0u64;
                let mut live = 0u64;
                if template
                    .draw.receiving_client_template
                    .as_ref()
                    .is_some_and(|t| t.has_whole_player_auto_heal())
                {
                    live |= 1 << 3;
                }
                if template.upgrades.horde_update.is_some() {
                    uncond |= 1 << 7;
                }
                if !template.transport.railed_path_prefix_name.is_empty()
                    && template.docking.dock_kind == crate::game_logic::DockKind::RailedTransport
                {
                    uncond |= 1 << 20;
                }
                if template
                    .draw.receiving_client_template
                    .as_ref()
                    .is_some_and(|t| t.railed_dock.is_some())
                {
                    uncond |= 1 << 21;
                }
                if template
                    .construction.production_exit_metadata
                    .is_some_and(|m| m.is_queue())
                {
                    uncond |= 1 << 22;
                }
                if template.plays(crate::game_logic::Role::Ambulance) {
                    live |= 1 << 23;
                }
                if template.classification.has_point_defense_laser != Some(false) {
                    live |= 1 << 24;
                }
                if template
                    .draw.receiving_client_template
                    .as_ref()
                    .is_some_and(|t| t.spawn_behavior().is_some())
                {
                    live |= 1 << 25;
                }
                if template.classification.has_propaganda_tower_behavior == Some(true) {
                    uncond |= 1 << 31;
                }
                if template.is_kind_of(crate::game_logic::KindOf::WaveGuide)
                    || template.plays(crate::game_logic::Role::WaveGuide)
                {
                    uncond |= 1 << 32;
                }
                if template.plays(crate::game_logic::Role::MicrowaveTank) {
                    uncond |= 1 << 35;
                }
                if template
                    .draw.receiving_client_template
                    .as_ref()
                    .is_some_and(|t| t.railroad.is_some())
                    || (template.draw.receiving_client_template.is_none()
                        && crate::game_logic::host_railroad::is_railroad_template(&template.name))
                {
                    uncond |= 1 << 45;
                }
                template.classification.static_frame_mask = Some(uncond);
                template.classification.static_live_frame_mask = live;
                template.classification.is_bridge_span_name = Some(
                    generals_sim::bridge_behavior::is_bridge_span_template(&template.name),
                );
                let bytes = template.name.as_bytes();
                let has_icase = |needle: &[u8]| {
                    bytes.len() >= needle.len()
                        && bytes
                            .windows(needle.len())
                            .any(|w| w.eq_ignore_ascii_case(needle))
                };
                template.classification.is_mobile_name_fallback = Some(
                    has_icase(b"dozer") || has_icase(b"worker") || has_icase(b"construction"),
                );
            }
        }
    }

    /// Admit a resolved weapon catalog for this world's already admitted Object
    /// definitions. This is an application boundary: weapons cannot be replaced
    /// after live objects have captured their immutable rows.
    pub fn admit_receiving_weapon_snapshot(
        &mut self,
        weapons: Vec<(String, generals_sim::weapon::WeaponDefinition)>,
    ) -> Result<(), String> {
        if !self.objects.registered_is_empty() {
            return Err("Receiving weapon content must be admitted before live Objects".into());
        }
        let definitions = self
            .definitions.object_content.receiving_object_definitions
            .as_ref()
            .map(|rows| {
                rows.rows()
                    .map(|row| (row.name.clone(), (**row).clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.admit_weapon_content_snapshot(weapons, &definitions)
    }

    /// Admit an already-resolved archive snapshot transactionally. Definitions
    /// are immutable content; neither parsing nor rejection invokes callbacks.
    pub(in crate::game_logic) fn admit_weapon_content_snapshot(
        &mut self,
        weapons: Vec<(String, generals_sim::weapon::WeaponDefinition)>,
        definitions: &[(String, ObjectDefinition)],
    ) -> Result<(), String> {
        let catalog = WeaponCatalog::from_named_definitions(weapons)
            .map_err(|error| error.to_string())?;
        self.admit_weapon_catalog(catalog, definitions)
    }

    pub(in crate::game_logic) fn admit_weapon_catalog(
        &mut self,
        catalog: WeaponCatalog,
        definitions: &[(String, ObjectDefinition)],
    ) -> Result<(), String> {
        let profiles=crate::game_logic::projectile_definitions::ProjectileDefinitions::from_effective_definitions(definitions.iter().map(|(name,row)|(name.as_str(),row)),self.rules.combat_rules.physics_definitions.base.gravity)?.with_locomotors(self.rules.combat_rules.locomotor_definitions.receiving());
        self.rules.combat_rules.weapon_definition_base = Some(catalog.clone());
        self.rules.combat_rules.weapon_definitions = Some(catalog);
        self.rules.combat_rules.projectile_definitions = profiles;
        Ok(())
    }

    pub(in crate::game_logic) fn admit_weapon_catalog_from_projections(
        &mut self,
        catalog: WeaponCatalog,
        projections: &crate::assets::ReceivingObjectDefinitions,
    ) -> Result<(), String> {
        let profiles =
            crate::game_logic::projectile_definitions::ProjectileDefinitions::from_effective_definitions(
                projections.rows().map(|row| (row.name.as_str(), row.as_ref())),
                self.rules.combat_rules.physics_definitions.base.gravity,
            )?
            .with_locomotors(self.rules.combat_rules.locomotor_definitions.receiving());
        self.rules.combat_rules.weapon_definition_base = Some(catalog.clone());
        self.rules.combat_rules.weapon_definitions = Some(catalog);
        self.rules.combat_rules.projectile_definitions = profiles;
        Ok(())
    }

    /// CPP GameLogic::loadMapINI: Map.ini then Solo.ini CREATE_OVERRIDES.
    /// Build detached rows and commit once; an earlier map's overrides never
    /// become the starting definitions for the next map.
    pub(in crate::game_logic) fn apply_receiving_weapon_overrides(
        &mut self,
        texts: &[String],
    ) -> Result<(), String> {
        let Some(base) = self.rules.combat_rules.weapon_definition_base.as_ref() else {
            return Ok(());
        };
        let catalog = base.with_overrides(texts).map_err(|error| error.to_string())?;
        self.rules.combat_rules.weapon_definitions = Some(catalog);
        Ok(())
    }

    /// Catalogue seeding core with no global state, used to characterize the
    /// exact-data-only policy in tests.
    #[cfg(test)]
    pub(crate) fn seed_asset_definition_templates_from_snapshot<I>(
        &mut self,
        definitions: I,
    ) -> usize
    where
        I: IntoIterator<Item = (String, ObjectDefinition)>,
    {
        self.seed_asset_definition_templates_from_snapshot_with_models(definitions, None)
    }

    /// Test-only detached projection, without an asset manager.
    #[cfg(test)]
    pub(super) fn seed_asset_definition_templates_from_snapshot_with_models<I>(
        &mut self,
        definitions: I,
        available_models: Option<&HashSet<String>>,
    ) -> usize
    where
        I: IntoIterator<Item = (String, ObjectDefinition)>,
    {
        self.seed_asset_definition_templates_from_snapshot_with_receiving(
            definitions,
            available_models,
            None,
        )
        .expect("Compatibility production admission is infallible")
    }

    /// Zero-clone receiving admission path: borrows already-Arc'd `ObjectDefinition`
    /// projections directly without cloning 2,115 `ObjectDefinition` graphs by value.
    pub(super) fn seed_asset_definition_templates_from_arcs(
        &mut self,
        definitions: &[std::sync::Arc<ObjectDefinition>],
        available_models: Option<&HashSet<String>>,
        receiving: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
    ) -> Result<usize, String> {
        let mut inserted = 0usize;
        for definition_arc in definitions {
            let definition = definition_arc.as_ref();
            let name = definition.name.trim();
            if name.is_empty() {
                continue;
            }

            if self.definitions.templates.contains_key(name) {
                if let Some(content) = receiving {
                    let mut template =
                        Self::build_template_from_object_definition_arc_with_receiving(
                            name,
                            definition_arc,
                            definition.get_primary_texture(),
                            Some(content),
                            self.rules.combat_rules.locomotor_definitions.receiving(),
                        )?;
                    template.modules.receiving_object_definition = Some(std::sync::Arc::clone(definition_arc));
                    self.definitions.templates.insert(name.to_owned(), template);
                    continue;
                }
            }

            let model_name = definition
                .model_name
                .as_deref()
                .map(str::trim)
                .filter(|model| !model.is_empty() && !model.eq_ignore_ascii_case("none"));
            let is_audio_only = model_name.is_none()
                && crate::game_logic::host_move_ambient_audio::definition_has_sound_ambient(
                    definition,
                );
            if model_name.is_none() && !is_audio_only && definition.source_declarations.is_none() {
                continue;
            }
            if Self::should_skip_map_object_template(name) && !is_audio_only {
                continue;
            }
            if let Some(model_name) = model_name {
                if let Some(available_models) = available_models {
                    let exact_key = Self::normalize_model_lookup_key(model_name);
                    if !available_models.contains(&exact_key) {
                        log::debug!(
                            "Not seeding retail template '{name}': exact W3D '{model_name}' is unavailable"
                        );
                        continue;
                    }
                }
            }

            let texture_hint = definition.get_primary_texture();
            let template = Self::build_template_from_object_definition_arc_with_receiving(
                name,
                definition_arc,
                texture_hint,
                receiving,
                self.rules.combat_rules.locomotor_definitions.receiving(),
            )?;
            self.definitions.templates.insert(name.to_owned(), template);
            inserted = inserted.saturating_add(1);
        }
        if let Some(content) = receiving {
            Self::bind_receiving_production_templates(&mut self.definitions.templates, content)?;
        }
        Ok(inserted)
    }

    #[cfg(test)]
    pub(super) fn seed_asset_definition_templates_from_snapshot_with_receiving<I>(
        &mut self,
        definitions: I,
        available_models: Option<&HashSet<String>>,
        receiving: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
    ) -> Result<usize, String>
    where
        I: IntoIterator<Item = (String, ObjectDefinition)>,
    {
        let definitions = definitions.into_iter().collect::<Vec<_>>();
        // Capture the complete resolved content before curated/model filters.
        // A later partial refresh must never replace the admitted base catalog.
        if self.definitions.object_content.receiving_object_definitions.is_none() {
            self.definitions.object_content.receiving_object_definitions = Some(
                crate::assets::ReceivingObjectDefinitions::new(definitions.iter().cloned()),
            );
        }
        let mut inserted = 0usize;
        for (name, definition) in definitions {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }

            // A receiving Object replaces a curated starter in full. A
            // partially enriched starter must never carry the canonical
            // definition identity as if its other authored fields were bound.
            if self.definitions.templates.contains_key(name) {
                if let Some(content) = receiving {
                    let mut template = Self::build_template_from_object_definition_with_receiving(
                        name,
                        &definition,
                        definition.get_primary_texture(),
                        Some(content),
                        self.rules.combat_rules.locomotor_definitions.receiving(),
                    )?;
                    template.modules.receiving_object_definition = self
                        .definitions.object_content.receiving_object_definitions
                        .as_ref()
                        .and_then(|definitions| definitions.get(name))
                        .cloned();
                    self.definitions.templates.insert(name.to_owned(), template);
                    continue;
                }
            }
            // Compatibility-only curated templates retain their host behavior.
            if let Some(template) = self.definitions.templates.get_mut(name) {
                if let Some(kind_of) = Self::object_definition_attr(&definition, "kindof") {
                    Self::apply_authored_semantic_kind_bits(template, &kind_of);
                    Self::apply_authored_capture_metadata(template, &kind_of, &definition);
                }
                let rider_change_normal_locomotors =
                    unambiguous_locomotors_for_set(&definition, "SET_NORMAL");
                Self::apply_authored_dock_and_contain_modules(
                    template,
                    &definition,
                    rider_change_normal_locomotors.as_deref(),
                    self.rules.combat_rules.locomotor_definitions.receiving(),
                );
                if definition_has_rider_change_contain(&definition) {
                    if let Some(locomotor) = rider_change_normal_locomotors
                        .as_deref()
                        .and_then(|names| names.first())
                    {
                        template.set_locomotor_name(locomotor);
                    }
                }
                apply_locomotor_set_names_from_definition(
                    template,
                    rider_change_normal_locomotors.as_deref(),
                    Self::object_definition_attr(&definition, "locomotor").as_deref(),
                );

                Self::apply_authored_parking_place_metadata(template, &definition);
                Self::apply_authored_flight_deck_metadata(template, &definition);
                Self::apply_authored_supply_truck_metadata(template, &definition);
                Self::apply_authored_stealth_upgrade_metadata(template, &definition);
                if let Some(content) = receiving {
                    Self::apply_receiving_stealth_update_metadata(template, name, content)?;
                } else {
                    Self::apply_authored_stealth_update_metadata(template, &definition);
                }
                Self::apply_authored_horde_and_visual_upgrade_metadata(template, &definition);
                // Starter templates are retained by the host before the full
                // Object INI catalogue is seeded.  They still need the exact
                // authored exit interface; otherwise a retail ChinaBarracks
                // silently falls back to the legacy/no-interface production
                // path solely because it already existed in the template map.
                Self::apply_authored_production_exit_metadata(template, &definition);
                Self::apply_authored_pilot_find_vehicle(template, &definition);
                Self::apply_authored_eject_pilot_die_metadata(template, &definition);
                Self::apply_authored_rebuild_hole_expose_die_metadata(template, &definition);
                Self::apply_authored_hack_internet_metadata(template, &definition);
                Self::apply_authored_special_power_module_metadata(
                    template,
                    &definition,
                    receiving,
                );
                Self::apply_authored_hacker_disable_building_metadata(
                    template,
                    &definition,
                    receiving,
                );
                Self::apply_authored_charge_plant_metadata(template, &definition);
                Self::apply_authored_special_ability_trigger_sound(template, &definition);

                Self::apply_authored_overcharge_metadata(template, &definition);
                Self::apply_authored_power_plant_update_metadata(template, &definition);
                Self::apply_authored_temporary_weapon_behavior_metadata(template, &definition);
                Self::apply_authored_physics_behavior_metadata(template, &definition);
                Self::apply_authored_structure_death_metadata(template, &definition);
                Self::apply_authored_geometry(template, &definition);
                Self::apply_authored_template_metadata(template, &definition);
                // Effective Object definitions select immutable weapon rows;
                // curated movement/render adapters cannot override those names.
                if let Some(name) = definition.base_weapon_name(0) {
                    template.set_primary_weapon_name(name);
                }
                if let Some(name) = definition.base_weapon_name(1) {
                    template.set_secondary_weapon_name(name);
                }
                if let Some(name) = definition.base_weapon_name(2) {
                    template.set_tertiary_weapon_name(name);
                }
                Self::apply_authored_weapon_set_create_policy(template, &definition);
                crate::game_logic::host_move_ambient_audio::apply_authored_audio_events(
                    template,
                    &definition,
                );

                // A mine-clear conditional primary is source authority only.
                // Clear any stale value when a resolved
                // ChildObject replaced its parent's WeaponSet collection.
                template.weapons.mine_clearing_primary_weapon = None;
                template.weapons.mine_clearing_primary_weapon_name = definition
                    .mine_clearing_primary_weapon_name()
                    .map(str::to_string);
                if definition.scale_was_specified {
                    template.set_asset_scale(definition.scale);
                }
                continue;
            }

            let model_name = definition
                .model_name
                .as_deref()
                .map(str::trim)
                .filter(|model| !model.is_empty() && !model.eq_ignore_ascii_case("none"));
            let is_audio_only = model_name.is_none()
                && crate::game_logic::host_move_ambient_audio::definition_has_sound_ambient(
                    &definition,
                );
            // C++ ThingFactory::newObject does not require render art. An
            // actual parsed Object may contain only behavior/client modules.
            // Uncaptured convenience rows retain their old admission contract;
            // they are not evidence of an authored model-less Object.
            if model_name.is_none() && !is_audio_only && definition.source_declarations.is_none() {
                continue;
            }
            if Self::should_skip_map_object_template(name) && !is_audio_only {
                continue;
            }
            if let Some(model_name) = model_name {
                if let Some(available_models) = available_models {
                    let exact_key = Self::normalize_model_lookup_key(model_name);
                    if !available_models.contains(&exact_key) {
                        log::debug!(
                            "Not seeding retail template '{name}': exact W3D '{model_name}' is unavailable"
                        );
                        continue;
                    }
                }
            }

            let texture_hint = definition.get_primary_texture().map(str::to_string);
            let template = Self::build_template_from_object_definition_with_receiving(
                name,
                &definition,
                texture_hint.as_deref(),
                receiving,
                self.rules.combat_rules.locomotor_definitions.receiving(),
            )?;
            self.definitions.templates.insert(name.to_string(), template);
            inserted = inserted.saturating_add(1);
        }
        if let Some(content) = receiving {
            // Seeding consumes detached definition values, but the cache must
            // retain this session's canonical handle for ownership checks.
            if let Some(definitions) = self.definitions.object_content.receiving_object_definitions.as_ref() {
                for template in self.definitions.templates.values_mut() {
                    if let Some(definition) = template
                        .modules.receiving_object_definition
                        .as_ref()
                        .and_then(|current| definitions.get(&current.name))
                    {
                        template.modules.receiving_object_definition =
                            Some(std::sync::Arc::clone(definition));
                    }
                }
            }
            Self::bind_receiving_production_templates(&mut self.definitions.templates, content)?;
        }
        self.refresh_receiving_client_templates();
        Ok(inserted)
    }

    pub(in super::super::super) fn register_object_create_overrides_overlay() {
        game_engine::common::thing::register_object_create_overrides_live_overlay(
            overlay_object_create_overrides_to_live,
        );
    }

    #[cfg(test)]
    pub(in super::super::super) fn apply_all_object_create_overrides(&mut self) -> usize {
        if self.definitions.object_content.receiving_module_content.is_some() {
            self.refresh_receiving_client_templates();
            return 0;
        }
        Self::register_object_create_overrides_overlay();
        let overrides = game_engine::common::thing::leftover_object_create_overrides();
        for entry in &overrides {
            self.apply_object_create_override(
                &entry.name,
                &entry.reskin_from,
                &entry.properties,
            );
        }
        overrides.len()
    }

    pub(in super::super::super) fn apply_pending_object_override(
        &mut self,
        template_name: &str,
    ) {
        if self.definitions.object_content.receiving_module_content.is_some() {
            self.refresh_receiving_client_templates();
            return;
        }
        if let Some(entry) =
            game_engine::common::thing::leftover_object_create_override(template_name)
        {
            self.apply_object_create_override(
                &entry.name,
                &entry.reskin_from,
                &entry.properties,
            );
        }
    }

    pub(in super::super::super) fn apply_object_create_override(
        &mut self,
        name: &str,
        reskin_from: &str,
        properties: &std::collections::HashMap<String, String>,
    ) {
        if self.definitions.object_content.receiving_module_content.is_some() {
            return;
        }
        // Common record_object_create_override already overlaid the live
        // catalog once (C++ parseObjectDefinition -> newOverride). Read it.
        let definition = object_definition_for_live(name, reskin_from, properties);
        let existing_key = if self.definitions.templates.contains_key(name) {
            Some(name.to_string())
        } else {
            self.definitions.templates
                .keys()
                .find(|existing| existing.eq_ignore_ascii_case(name))
                .cloned()
        };
        let Some(existing_key) = existing_key else {
            return;
        };
        let Some(template) = self.definitions.templates.get_mut(&existing_key) else {
            return;
        };
        Self::apply_object_definition_create_overrides(template, &definition);
    }

    #[cfg(test)]
    /// Keep immutable Object metadata on both initial admission and refresh.
    /// PartitionData excludes W3DDefaultDraw before onCreate; damage transitions
    /// likewise use the effective definition from this same template.
    pub(super) fn apply_authored_template_metadata(
        template: &mut ThingTemplate,
        definition: &crate::assets::ObjectDefinition,
    ) {
        Self::apply_authored_template_metadata_with_arc(template, definition, None);
    }

    pub(super) fn apply_authored_template_metadata_with_arc(
        template: &mut ThingTemplate,
        definition: &crate::assets::ObjectDefinition,
        definition_arc: Option<&std::sync::Arc<crate::assets::ObjectDefinition>>,
    ) {
        let shadow_number = |key| {
            Self::object_definition_attr(definition, key).and_then(|value| value.parse::<f32>().ok())
        };
        if let Some(size) = shadow_number("ShadowSizeX") {
            template.draw.shadow_size_x = size;
        }
        if let Some(size) = shadow_number("ShadowSizeY") {
            template.draw.shadow_size_y = size;
        }
        if let Some(offset) = shadow_number("ShadowOffsetX") {
            template.draw.shadow_offset_x = offset;
        }
        if let Some(offset) = shadow_number("ShadowOffsetY") {
            template.draw.shadow_offset_y = offset;
        }
        if let Some(shadow) = Self::object_definition_attr(definition, "Shadow") {
            template.draw.shadow_type =
                crate::game_logic::host_enum_table_residual::parse_shadow_type_bits(&shadow);
        }
        if let Some(texture) = Self::object_definition_attr(definition, "ShadowTexture") {
            let texture = texture.trim();
            template.draw.shadow_texture = (!texture.is_empty() && !texture.eq_ignore_ascii_case("none"))
                .then(|| texture.to_owned());
        }
        template.modules.turret_spawn_definition =
            Some(Box::new(crate::game_logic::object::turret_spawn_for_receiving_definition(definition)));
        template.body.armor_definitions.get_or_insert_with(|| {
            std::sync::Arc::new(generals_sim::armor::ArmorDefinitions::new())
        });
        template.modules.receiving_object_definition = definition.source_declarations.as_ref().map(|_| {
            definition_arc
                .map(std::sync::Arc::clone)
                .unwrap_or_else(|| std::sync::Arc::new(definition.clone()))
        });
        template.body.transition_damage_definition = Some(std::sync::Arc::new(
            crate::game_logic::host_transition_damage_fx::transition_damage_fx_config_for_definition(
                definition,
            ),
        ));
        template.draw.client_module_declarations =
            Some(definition.client_modules.clone().into_boxed_slice());
        if definition.source_declarations.is_some()
            || definition.model_name.is_some()
            || !definition.draw_modules.is_empty()
        {
            if let Some(arc) = definition_arc {
                template.set_authored_draw_models_from_arc(arc);
            } else {
                template.set_authored_draw_models(
                    definition.model_name.as_deref(),
                    &definition.draw_modules,
                );
            }
        }
        template.draw.default_draw_without_fog_memory = definition
            .draw_modules
            .iter()
            .any(|module| module.declaration.split_whitespace().next() == Some("W3DDefaultDraw"));
        template.draw.has_particle_sys_bones = definition.draw_modules.iter().any(|module| {
            module
                .condition_states
                .iter()
                .any(|state| !state.particle_sys_bones.is_empty())
        });
        template.draw.has_default_particle_sys_bones = template.draw.has_particle_sys_bones
            && definition.draw_modules.iter().any(|module| {
                module
                    .selected_condition_state_for_conditions(0)
                    .ok()
                    .flatten()
                    .is_some_and(|(idx, _)| !module.condition_states[idx].particle_sys_bones.is_empty())
            });
        template.draw.particle_sys_bone_condition_mask = if !template.draw.has_particle_sys_bones {
            0
        } else if template.draw.has_default_particle_sys_bones {
            u128::MAX
        } else {
            let mut mask = 0u128;
            for module in &definition.draw_modules {
                let particle_states: Vec<_> = module
                    .condition_states
                    .iter()
                    .filter(|state| !state.is_transition && !state.particle_sys_bones.is_empty())
                    .collect();
                if particle_states.is_empty() {
                    continue;
                }
                // A zero-mask non-particle default state always wins selection
                // over a zero-overlap particle state (yes_extraneous 0). Without
                // it a particle state could be selected on zero matching bits,
                // so the condition mask cannot prove a skip — stay conservative.
                let has_clean_zero_default = module.condition_states.iter().any(|state| {
                    !state.is_transition
                        && state.particle_sys_bones.is_empty()
                        && state.condition_set_masks().iter().any(|m| *m == Some(0))
                });
                let mut module_mask = 0u128;
                let mut conservative = !has_clean_zero_default;
                for state in particle_states {
                    for set_mask in state.condition_set_masks().iter() {
                        match set_mask {
                            Some(bits) if *bits != 0 => module_mask |= bits,
                            // Parse failure or a zero-mask particle state can be
                            // selected with zero overlap: no skip is provable.
                            _ => conservative = true,
                        }
                    }
                }
                mask |= if conservative { u128::MAX } else { module_mask };
            }
            if mask == 0 { u128::MAX } else { mask }
        };
        template.draw.has_origin_particle_sys_bones = template.draw.has_particle_sys_bones
            && definition.draw_modules.iter().any(|module| {
                module.condition_states.iter().any(|state| {
                    state.particle_sys_bones.iter().any(|(bone, _)| {
                        bone.trim().is_empty() || bone.eq_ignore_ascii_case("none")
                    })
                })
            });
        template.classification.has_missile_launcher_behavior = Some(definition.behavior_modules.iter().any(
            |module| {
                module
                    .class_name
                    .eq_ignore_ascii_case("MissileLauncherBuildingUpdate")
            },
        ));
        template.classification.has_point_defense_laser = Some(definition.behavior_modules.iter().any(|module| {
            module
                .class_name
                .eq_ignore_ascii_case("PointDefenseLaserUpdate")
        }));
        template.classification.has_propaganda_tower_behavior =
            Some(definition.behavior_modules.iter().any(|module| {
                module
                    .class_name
                    .eq_ignore_ascii_case("PropagandaTowerBehavior")
            }));
    }

    pub(super) fn apply_object_definition_create_overrides(
        template: &mut ThingTemplate,
        definition: &crate::assets::ObjectDefinition,
    ) {
        Self::apply_object_definition_create_overrides_with_receiving(
            template, definition, None, None,
        )
        .expect("Compatibility production admission is infallible");
    }

    pub(super) fn apply_object_definition_create_overrides_with_receiving(
        template: &mut ThingTemplate,
        definition: &crate::assets::ObjectDefinition,
        receiving: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> Result<(), String> {
        Self::apply_object_definition_create_overrides_with_receiving_arc(
            template,
            definition,
            None,
            receiving,
            locomotors,
        )
    }

    pub(super) fn apply_object_definition_create_overrides_with_receiving_arc(
        template: &mut ThingTemplate,
        definition: &crate::assets::ObjectDefinition,
        definition_arc: Option<&std::sync::Arc<crate::assets::ObjectDefinition>>,
        receiving: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> Result<(), String> {
        Self::apply_authored_template_metadata_with_arc(template, definition, definition_arc);
        if !definition.display_name.is_empty() {
            template.display_name = definition.display_name.clone();
        }
        if let Some(hit_points) = definition.hit_points {
            if hit_points.is_finite() {
                template.set_health(hit_points);
            }
        }
        if receiving.is_some() {
            Self::apply_authored_body_definition(template, definition);
        }
        if definition.scale_was_specified {
            template.set_asset_scale(definition.scale);
        }
        if let Some(model_name) = definition.model_name.as_deref() {
            let model_name = model_name.trim();
            if !model_name.is_empty() && !model_name.eq_ignore_ascii_case("none") {
                template.set_model(model_name);
            }
        }

        let kind_of = Self::object_definition_attr(definition, "kindof").unwrap_or_default();
        if !kind_of.is_empty() {
            Self::apply_authored_semantic_kind_bits(template, &kind_of);
            Self::apply_authored_capture_metadata(template, &kind_of, definition);
            Self::add_faction_structure_kind_bits(template, &kind_of);
            let lower = kind_of.to_ascii_lowercase();
            if lower.contains("selectable") {
                template.add_kind_of(KindOf::Selectable);
            }
        }

        if let Some(sight) = Self::object_definition_attr(definition, "visionrange")
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
        {
            template.vision.sight_range = sight;
        }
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
        if let Some(cost) = Self::object_definition_attr(definition, "buildcost")
            .and_then(|s| s.trim().parse::<u32>().ok())
        {
            template.construction.build_cost.supplies = cost;
        }
        if let Some(build_time) = Self::object_definition_attr(definition, "buildtime")
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|value| value.is_finite())
        {
            template.construction.build_time = build_time;
        }
        if let Some(refund_value) = Self::object_definition_attr(definition, "refundvalue") {
            if let Ok(value) = refund_value.trim().parse::<u16>() {
                template.construction.refund_value = value;
            }
        }
        if let Some(wname) = definition.base_weapon_name(0) {
            template.set_primary_weapon_name(wname);
        }
        if let Some(wname) = definition.base_weapon_name(1) {
            template.set_secondary_weapon_name(wname);
        }
        if let Some(wname) = definition.base_weapon_name(2) {
            template.set_tertiary_weapon_name(wname);
        }
        Self::apply_authored_weapon_set_create_policy(template, definition);

        let rider_change_normal_locomotors =
            unambiguous_locomotors_for_set(definition, "SET_NORMAL");
        Self::apply_authored_dock_and_contain_modules(
            template,
            definition,
            rider_change_normal_locomotors.as_deref(),
            locomotors,
        );
        Self::apply_authored_parking_place_metadata(template, definition);
        Self::apply_authored_flight_deck_metadata(template, definition);
        Self::apply_authored_supply_truck_metadata(template, definition);
        Self::apply_authored_stealth_upgrade_metadata(template, definition);
        Self::apply_authored_horde_and_visual_upgrade_metadata(template, definition);
        Self::apply_authored_production_exit_metadata(template, definition);
        Self::apply_authored_pilot_find_vehicle(template, definition);
        Self::apply_authored_eject_pilot_die_metadata(template, definition);
        Self::apply_authored_rebuild_hole_expose_die_metadata(template, definition);
        Self::apply_authored_hack_internet_metadata(template, definition);
        Self::apply_authored_special_power_module_metadata(template, definition, receiving);
        Self::apply_authored_hacker_disable_building_metadata(template, definition, receiving);
        Self::apply_authored_charge_plant_metadata(template, definition);
        Self::apply_authored_special_ability_trigger_sound(template, definition);

        Self::apply_authored_overcharge_metadata(template, definition);
        Self::apply_authored_power_plant_update_metadata(template, definition);
        Self::apply_authored_temporary_weapon_behavior_metadata(template, definition);
        Self::apply_authored_physics_behavior_metadata(template, definition);
        Self::apply_authored_structure_death_metadata(template, definition);
        Self::apply_authored_geometry(template, definition);
        if let Some(content) = receiving {
            Self::apply_receiving_stealth_update_metadata(template, &definition.name, content)?;
        } else {
            Self::apply_authored_stealth_update_metadata(template, definition);
        }
        apply_production_prerequisites_from_definition(template, definition, receiving)?;
        Ok(())
    }

    pub(in super::super::super) fn add_faction_structure_kind_bits(
        template: &mut ThingTemplate,
        kind_of: &str,
    ) {
        let compact_kind_of = kind_of.replace('_', "");
        let mappings = [
            ("fsbarracks", KindOf::FSBarracks),
            ("fswarfactory", KindOf::FSWarFactory),
            ("fsairfield", KindOf::FSAirfield),
            ("fsinternetcenter", KindOf::FSInternetCenter),
            ("fspower", KindOf::FSPower),
            ("fsbasedefense", KindOf::FSBaseDefense),
            ("fssupplydropzone", KindOf::FSSupplyDropzone),
            ("fssupplycenter", KindOf::FSSupplyCenter),
            ("fssuperweapon", KindOf::FSSuperweapon),
            ("fsstrategycenter", KindOf::FSStrategyCenter),
            ("fsfake", KindOf::FSFake),
            ("fstechnology", KindOf::FSTechnology),
            ("fsblackmarket", KindOf::FSBlackMarket),
            ("fsadvancedtech", KindOf::FSAdvancedTech),
            ("techbasedefense", KindOf::TechBaseDefense),
            ("canrappel", KindOf::CanRappel),
            ("parachutable", KindOf::Parachutable),
        ];

        for (token, kind) in mappings {
            if compact_kind_of.contains(token) {
                template.add_kind_of(kind);
            }
        }
    }

    pub(in super::super::super) fn object_definition_attr(
        definition: &ObjectDefinition,
        key: &str,
    ) -> Option<String> {
        definition
            .attributes
            .iter()
            .find_map(|(attr, value)| attr.eq_ignore_ascii_case(key).then(|| value.clone()))
    }

    pub(in super::super::super) fn is_model_asset_available(asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>, model_name: &str) -> bool {
        let model_name = model_name.trim();
        if model_name.is_empty() {
            return false;
        }

        let Some(manager_arc) = asset_manager else {
            // Keep gameplay path permissive during early startup or in tests
            // where the asset manager may not be initialized.
            return true;
        };
        let Ok(mut manager) = manager_arc.lock() else {
            return true;
        };

        let w3d_filename = if model_name.to_ascii_lowercase().ends_with(".w3d") {
            model_name.to_string()
        } else {
            format!("{model_name}.w3d")
        };

        let mut candidates = vec![
            format!("art/w3d/{w3d_filename}"),
            format!("Art/W3D/{w3d_filename}"),
            w3d_filename.clone(),
            format!("data/w3d/{w3d_filename}"),
            format!("models/{w3d_filename}"),
        ];
        candidates.push(candidates[0].to_ascii_uppercase());
        candidates.push(candidates[0].to_ascii_lowercase());

        candidates
            .into_iter()
            .any(|candidate| manager.can_open_file_sync(&candidate))
    }

    pub(in super::super::super) fn resolve_spawn_model_name(asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>, model_name: &str) -> Option<String> {
        if Self::is_model_asset_available(asset_manager, model_name) {
            return Some(
                model_name
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(model_name)
                    .trim()
                    .trim_end_matches(".w3d")
                    .trim_end_matches(".W3D")
                    .to_string(),
            );
        }

        let requested_key = Self::normalize_model_lookup_key(model_name);
        let manager_arc = asset_manager?;
        let manager = manager_arc.lock().ok()?;
        Self::find_exact_available_model_name(
            &requested_key,
            manager.list_available_models().into_iter(),
        )
    }

    /// Locate the requested retail W3D by canonical basename only.
    ///
    /// C++ W3DModelDraw selects damage, construction, snow, and faction state
    /// meshes through its ConditionState graph.  A nearest-name heuristic here
    /// would silently render the wrong state, so an unavailable pristine model
    /// remains unavailable instead of being substituted.
    pub(in super::super::super) fn find_exact_available_model_name<I>(
        requested_key: &str,
        mut available_models: I,
    ) -> Option<String>
    where
        I: Iterator<Item = String>,
    {
        let requested_key = Self::normalize_model_lookup_key(requested_key);
        available_models.find_map(|available_model| {
            let candidate_key = Self::normalize_model_lookup_key(&available_model);
            if candidate_key != requested_key {
                return None;
            }
            Some(
                available_model
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&available_model)
                    .trim_end_matches(".w3d")
                    .trim_end_matches(".W3D")
                    .to_string(),
            )
        })
    }

    pub(in super::super::super) fn normalize_model_lookup_key(model_name: &str) -> String {
        model_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(model_name)
            .trim()
            .trim_end_matches(".w3d")
            .trim_end_matches(".W3D")
            .to_ascii_lowercase()
    }

    /// Build a visual-only fallback only when the authored W3D basename
    /// exists in the mounted archive.  C++ ObjectReskin / W3DTreeDraw load
    /// `ModelName` (PTXPine03), never the object identity (TreeSpruce03).
    /// Do not invent geometry when the base Generals mesh is absent.
    pub(in super::super::super) fn build_fallback_template(
        asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
        template_name: &str,
    ) -> Option<ThingTemplate> {
        let lower = template_name.to_ascii_lowercase();
        let mut template = ThingTemplate::new(template_name);
        template.set_health(250.0);
        let authored = crate::assets::drawable_w3d_model_key(asset_manager, template_name);
        let probe = if authored.is_empty() {
            template_name
        } else {
            authored.as_str()
        };
        let fallback_model_name = Self::resolve_spawn_model_name(asset_manager, probe)?;
        template.set_model(&fallback_model_name);

        if let Some(manager_arc) = asset_manager {
            if let Ok(manager) = manager_arc.lock() {
                if let Some(texture_name) = manager.get_texture_for_object(template_name) {
                    if !texture_name.is_empty() && !texture_name.eq_ignore_ascii_case("none") {
                        template.draw.texture_name = Some(texture_name);
                    }
                }
            }
        }

        // This path is visual-only: no parsed Object definition means no
        // gameplay evidence for KINDOF_SUPPLY_SOURCE.  Keep the existing
        // mesh fallback policy, but never manufacture a Gather target from a
        // basename such as "SupplyDock" or "Crate".
        let is_structure = Self::should_spawn_fallback_template(template_name);

        if is_structure {
            template
                .add_kind_of(KindOf::Structure)
                .add_kind_of(KindOf::Attackable);
        }

        if lower.contains("commandcenter") {
            template
                .add_kind_of(KindOf::Structure)
                .add_kind_of(KindOf::CommandCenter);
        }
        // Faction drop-off buildings only — not map SupplyDock/SupplyPile sources.
        if is_structure
            && (lower.contains("supplycenter")
                || lower.contains("supplystash")
                || lower.contains("supplydropzone")
                || lower == "supplycenter")
        {
            template.add_kind_of(KindOf::SupplyCenter);
        }

        Some(template)
    }

    pub(in super::super::super) fn build_visual_fallback_template(
        asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
        template_name: &str,
    ) -> Option<ThingTemplate> {
        let template = Self::build_fallback_template(asset_manager, template_name)?;
        let model_name = template.model_name.as_deref()?.trim();
        if model_name.is_empty() || !Self::is_model_asset_available(asset_manager, model_name) {
            return None;
        }
        Some(template)
    }

    pub fn player_id_for_team(&self, team: Team) -> Option<u32> {
        self.roster.players
            .values()
            .find(|player| player.team == team)
            .map(|player| player.id)
    }

    /// Return a player only when a faction has exactly one active host owner.
    /// This preserves legacy team-only spawns for simple worlds without
    /// silently assigning them to the first of two same-faction players.
    pub fn unique_player_id_for_team(&self, team: Team) -> Option<u32> {
        if team == Team::Neutral {
            return None;
        }
        let mut player_ids = self
            .roster.players
            .values()
            .filter(|player| player.is_alive && player.team == team)
            .map(|player| player.id);
        let first = player_ids.next()?;
        player_ids.next().is_none().then_some(first)
    }
}

#[test]
fn worker_shadow_texture_survives_retail_object_admission_and_partial_refresh() {
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            "Object GLAInfantryWorker\n  Shadow = SHADOW_DECAL\n  ShadowSizeX = 14;\n  ShadowSizeY = 14;\n  ShadowTexture = ShadowI;\nEnd\n",
            "GLAInfantry.ini",
        )
        .unwrap();
    let definition = parser.get_definition("GLAInfantryWorker").unwrap();
    assert_eq!(definition.get_primary_texture(), None);
    let mut template =
        GameLogic::build_template_from_object_definition("GLAInfantryWorker", definition, None);
    let assert_shadow = |template: &ThingTemplate| {
        assert_eq!(
            template.draw.shadow_type,
            crate::game_logic::host_enum_table_residual::SHADOW_DECAL,
        );
        assert_eq!((template.draw.shadow_size_x, template.draw.shadow_size_y), (14.0, 14.0));
        assert_eq!(template.draw.shadow_texture.as_deref(), Some("ShadowI"));
    };
    assert_shadow(&template);
    let mut partial = ObjectDefinition::new("GLAInfantryWorker".into());
    partial.display_name = "Worker alias".into();
    GameLogic::apply_object_definition_create_overrides(&mut template, &partial);
    assert_eq!(template.display_name, "Worker alias");
    assert_shadow(&template);

    let mut existing = ThingTemplate::new("GLAInfantryWorker");
    GameLogic::apply_authored_template_metadata(&mut existing, definition);
    assert_shadow(&existing);
}

#[test]
fn particle_sys_bone_condition_mask_tracks_particle_state_conditions() {
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            "Object BoneMaskProbe\n  Draw = W3DModelDraw BoneDraw\n    DefaultConditionState\n      Model = BoneMaskProbe.w3d\n    End\n    ConditionState = DAMAGED\n      Model = BoneMaskProbeD.w3d\n      ParticleSysBone = fire FireSmall\n    End\n  End\nEnd\n",
            "BoneMaskProbe.ini",
        )
        .unwrap();
    let definition = parser.get_definition("BoneMaskProbe").unwrap();
    let mut template = ThingTemplate::new("BoneMaskProbe");
    GameLogic::apply_authored_template_metadata(&mut template, definition);
    let bit = |name: &str| {
        let index = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(name)
            .expect("known C++ ModelCondition flag");
        1u128
            .checked_shl(u32::try_from(index).unwrap())
            .expect("condition bit fits retained u128 bank")
    };
    let damaged = bit("DAMAGED");
    let moving = bit("MOVING");
    assert!(template.draw.has_particle_sys_bones);
    assert!(
        !template.draw.has_default_particle_sys_bones,
        "the clean zero-mask default carries no bones"
    );
    assert_eq!(
        template.draw.particle_sys_bone_condition_mask, damaged,
        "only the DAMAGED particle state contributes its condition mask"
    );
    // The fast skip: MOVING-only bits never select the DAMAGED bone state.
    assert_eq!(moving & template.draw.particle_sys_bone_condition_mask, 0);
    // DAMAGED bits must still scan (and therefore emit) the particle bones.
    assert_ne!(damaged & template.draw.particle_sys_bone_condition_mask, 0);
}

#[test]
fn particle_sys_bone_condition_mask_conservative_without_clean_default() {
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            "Object BoneMaskNoDefault\n  Draw = W3DModelDraw BoneDraw\n    ConditionState = DAMAGED\n      Model = BoneMaskNoDefaultD.w3d\n      ParticleSysBone = fire FireSmall\n    End\n  End\nEnd\n",
            "BoneMaskNoDefault.ini",
        )
        .unwrap();
    let definition = parser.get_definition("BoneMaskNoDefault").unwrap();
    let mut template = ThingTemplate::new("BoneMaskNoDefault");
    GameLogic::apply_authored_template_metadata(&mut template, definition);
    assert!(template.draw.has_particle_sys_bones);
    assert_eq!(
        template.draw.particle_sys_bone_condition_mask,
        u128::MAX,
        "no zero-mask default means zero-overlap selection is possible"
    );
}
