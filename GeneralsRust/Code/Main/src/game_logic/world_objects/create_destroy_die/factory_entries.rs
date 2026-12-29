//! Spawn template admission, projectile creation, instant line-build
//! structures, and exact-team / initial-team factory entry wrappers.

use super::*;

impl GameLogic {
    /// Look up and read-lock an exact `Team` instance by numeric ID.
    pub(super) fn with_exact_team_entry<R>(
        &self,
        identity: u32,
        missing_message: &str,
        action: impl FnOnce(&gamelogic::team::Team) -> generals_sim::GameLogicResult<R>,
    ) -> generals_sim::GameLogicResult<R> {
        let factory = self
            .team_factory
            .lock()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
        let selected = factory
            .instances()
            .find_by_id(identity)
            .ok_or_else(|| generals_sim::GameLogicError::Configuration(missing_message.into()))?;
        let selected = selected
            .read()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
        action(&selected)
    }

    /// Weapon.cpp creates a projectile on the firing controller's default
    /// Team, including the reserved neutral Player. The generic production
    /// helper above intentionally rejects neutral construction.
    pub(crate) fn create_projectile_for_controller_with_effects(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(team) = self.roster.players.get(&owner_player_id).map(|player| player.team) else {
            return Ok(None);
        };
        // This is a weapon spawn, not map-object ingestion. Materialize an
        // admitted projectile before the factory's map skip-list check so a
        // valid projectile name on that list remains spawnable.
        if self.definitions.object_content.receiving_module_content.is_some()
            && !self.ensure_host_spawn_template(template_name)
        {
            return Ok(None);
        }
        let Some(id) = self.create_object_with_initial_team_and_ui_checked(
            template_name,
            team,
            Some(owner_player_id),
            position,
            FactoryCreationPurpose::AtCreation,
            None,
            None,
            ui,
        )?
        else {
            return Ok(None);
        };
        self.apply_cash_bounty_on_object_created(id);
        Ok(Some(id))
    }

    /// Create a weapon projectile with the same birth checks as other factory
    /// callers; callbacks may retire or replace the object before returning.
    pub(crate) fn create_projectile_with_birth_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        team_identity: Option<u32>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        if self.definitions.object_content.receiving_module_content.is_some()
            && !self.ensure_host_spawn_template(template_name)
        {
            return Ok(None);
        }
        let team_name = if let Some(identity) = team_identity {
            Some(
                self.with_exact_team_entry(
                    identity,
                    "projectile's captured Team identity is missing",
                    |selected| Ok(selected.get_name().as_str().to_owned()),
                )
                .map_err(|error| CheckedFactoryError {
                    error,
                    committed: None,
                })?,
            )
        } else {
            None
        };
        let mut birth = None;
        let creation = self.create_object_with_initial_team_and_ui_birth_checked(
            template_name,
            team,
            owner_player_id,
            position,
            FactoryCreationPurpose::AtCreation,
            team_identity
                .zip(team_name.as_deref())
                .map(|(id, name)| (name, id, true)),
            None,
            ui,
            Some(&mut birth),
        );
        self.complete_birth_checked_creation(creation, birth)
    }

    #[cfg(test)]
    /// C++ BuildAssistant::buildObjectNow's instant structure arm. Command
    /// admission owns capability/prerequisites; the factory preserves initial
    /// UNDER_CONSTRUCTION through onCreate without creating a dozer scaffold.
    pub(crate) fn create_instant_line_build_object_for_player(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        orientation: f32,
        producer_id: ObjectId,
    ) -> Option<ObjectId> {
        self.create_instant_line_build_object_for_player_with_effects(
            template_name,
            owner_player_id,
            position,
            orientation,
            producer_id,
            &mut Default::default(),
        )
        .expect("instant line build completion must finish")
    }

    pub(crate) fn create_instant_line_build_object_for_player_with_effects(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        orientation: f32,
        producer_id: ObjectId,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        if self
            .roster.players
            .get(&owner_player_id)
            .is_none_or(Player::is_reserved_neutral)
        {
            return Ok(None);
        }
        let Some(producer) = self.objects.get(&producer_id) else {
            return Ok(None);
        };
        if !producer.is_alive()
            || self.player_owner_for_host_object(producer) != Some(owner_player_id)
        {
            return Ok(None);
        }
        self.create_prepared_instant_structure_with_effects(
            template_name,
            owner_player_id,
            position,
            orientation,
            Some(producer_id),
            ui,
        )
    }

    /// AISkirmishPlayer.cpp:1081 invokes buildStructureNow even at frame zero.
    /// Only the instant completion callback should count the replacement.
    pub(crate) fn build_initial_skirmish_structure(
        &mut self,
        template: &str,
        owner: u32,
        position: Vec3,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        if !self.ensure_host_spawn_template(template) {
            return None;
        }
        if !self.definitions.templates.get(template)?.is_kind_of(KindOf::Structure) {
            return self.create_object_for_player_with_effects(template, owner, position, None, ui);
        }
        let id = self
            .create_prepared_instant_structure_with_effects(template, owner, position, 0.0, None, ui)
            .unwrap_or_else(|error| {
                log::error!("{error}");
                None
            })?;
        let birth = std::sync::Arc::downgrade(&self.host_object(id)?.display.visual_draw_identity_token);
        self.set_object_under_construction_with_effects(id, false, ui);
        if !self.object_birth_matches(id, &birth) {
            return None;
        }
        self.host_object_mut(id)?.status.reconstructing = false;
        self.apply_researched_player_upgrades_to_object_with_effects(id, ui);
        if !self.object_birth_matches(id, &birth) {
            return None;
        }
        self.check_owned_ai_completed_supply_structure(owner, id);
        Some(id)
    }

    /// The structure arm of BuildAssistant::buildObjectNow after clearance.
    /// A campaign InitiallyBuilt placement has no constructor Object.
    pub(in crate::game_logic) fn create_prepared_instant_structure_with_effects(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        orientation: f32,
        producer_id: Option<ObjectId>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(player) = self.roster.players.get(&owner_player_id) else {
            return Ok(None);
        };
        if player.is_reserved_neutral() {
            return Ok(None);
        }
        let team = player.team;
        // This structure seam does not pretend to implement the original
        // non-structure arm's Player::onUnitCreated / VoiceCreated policy.
        if !self.ensure_host_spawn_template(template_name)
            || !self
                .definitions.templates
                .get(template_name)
                .is_some_and(|template| template.is_kind_of(KindOf::Structure))
        {
            return Ok(None);
        }
        // CPP newObject invokes onCreate before BuildAssistant installs the
        // producer and requested terrain pose. Keep the factory's initial pose.
        let Some(id) = self.create_object_with_initial_team_and_ui_checked(
            template_name,
            team,
            Some(owner_player_id),
            Vec3::ZERO,
            FactoryCreationPurpose::InstantLineBuild,
            None,
            None,
            ui,
        )?
        else {
            return Ok(None);
        };
        let mut ground_position = position;
        ground_position.y = self.raw_terrain_ground_height_at(position);
        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(None);
        };
        let birth = std::sync::Arc::downgrade(&object.display.visual_draw_identity_token);
        object.work.producer_id = producer_id;
        if !self.set_owned_object_position_with_effects(id, ground_position, self.timing.frame, ui)
            || !self.object_birth_matches(id, &birth)
        {
            return Ok(None);
        }
        {
            let Some(object) = self.objects.get_mut(&id) else {
                return Ok(None);
            };
            object.set_orientation_with_partition_owner(orientation, &mut self.partition_manager);
        }
        self.feedback.movement_events.record(
            self.timing.frame,
            id,
            Some([ground_position.x, ground_position.y, ground_position.z]),
        );
        self.block_structure_object_path(id);
        if let Some(object) = self.objects.get(&id)
            && object.is_kind_of(KindOf::WalkOnTopOfWall)
        {
            let wall_height = self.pathfind_ai_rules().wall_height;
            self.pathfinding_system
                .add_wall_piece_from_object(object, wall_height);
        }
        // Player's completion policy precedes CreateModule::onBuildComplete.
        // Neither operation is the ordinary Dozer completion notification.
        self.complete_owned_structure_player_with_effects(id, owner_player_id, false, None, ui)?;
        if !self.object_birth_matches(id, &birth) {
            return Ok(None);
        }
        if producer_id.is_some() {
            self.apply_create_modules_on_build_complete_with_effects(id, None, ui);
        } else {
            self.apply_create_modules_on_build_complete_with_effects_checked(id, None, ui)?;
        }
        if !self.object_birth_matches(id, &birth) {
            return Ok(None);
        }
        if let Some(object) = self.objects.get_mut(&id) {
            object.stamp_partition_value_threat_with_partition_owner(&mut self.partition_manager);
        }
        self.apply_cash_bounty_on_object_created(id);
        Ok(Some(id))
    }

    /// Bind `template_name` to an already-loaded host ThingTemplate.
    ///
    /// C++ `ThingFactory` is filled once in `GameEngine::init`. The host catalog
    /// (`self.templates` plus AssetManager object definitions loaded at boot)
    /// is the equivalent already-loaded set. Never call
    /// `TheThingFactory::find_template` here: that helper lazy-inits every
    /// Object INI (14s+ on Lone Eagle).
    pub(crate) fn ensure_host_spawn_template(&mut self, template_name: &str) -> bool {
        // The production receiving route resolves only its admitted content.
        // Global asset aliases/pending overrides are compatibility adapters.
        if let Some(content) = &self.definitions.object_content.receiving_module_content {
            let Some(plan) = content.admitted_template(template_name) else {
                return false;
            };
            let Some(definition) = self
                .definitions.object_content.receiving_object_definitions
                .as_ref()
                .and_then(|definitions| definitions.get(template_name))
                .cloned()
            else {
                log::error!("Receiving Object '{template_name}' has no host definition projection");
                return false;
            };
            if let Some(template) = self.definitions.templates.get_mut(template_name).filter(|template| {
                template
                    .modules.receiving_object_definition
                    .as_ref()
                    .is_some_and(|existing| std::sync::Arc::ptr_eq(existing, &definition))
            }) {
                template.install_receiving_client_plan(plan);
                return true;
            }
            let mut template = match Self::build_template_from_object_definition_with_receiving(
                template_name,
                &definition,
                definition.get_primary_texture(),
                Some(content),
                self.rules.combat_rules.locomotor_definitions.receiving(),
            ) {
                Ok(template) => template,
                Err(error) => {
                    log::error!("Receiving Object '{template_name}' is invalid: {error}");
                    return false;
                }
            };
            template.modules.receiving_object_definition = Some(definition);
            template.draw.receiving_client_template =
                Some(crate::game_logic::thing::ReceivingClientTemplate::new(plan));
            self.definitions.templates.insert(template_name.to_owned(), template);
            self.definitions.template_cache.unresolved_spawn_templates.remove(template_name);
            return true;
        }
        if self.definitions.templates.contains_key(template_name) {
            self.apply_pending_object_override(template_name);
            return true;
        }
        if let Some(canonical) = self
            .definitions.templates
            .keys()
            .find(|name| name.eq_ignore_ascii_case(template_name))
            .cloned()
            && let Some(template) = self.definitions.templates.get(&canonical).cloned()
        {
            self.definitions.templates.insert(template_name.to_string(), template);
            self.apply_pending_object_override(template_name);
            return true;
        }
        if self.definitions.template_cache.unresolved_spawn_templates.contains(template_name) {
            return false;
        }

        let mut injected = false;
        let application_assets = self.application_assets();
        let should_spawn_fallback = Self::should_spawn_fallback_template(template_name);

        if let Some(template) = application_assets.as_deref().and_then(|assets| {
            Self::build_template_from_asset_definition_with_assets(assets, template_name)
        }) {
            let missing_model = template
                .model_name
                .as_deref()
                .filter(|model| {
                    !Self::is_model_asset_available(application_assets.as_deref(), model)
                })
                .map(|model| model.to_string());

            if missing_model.is_none() || should_spawn_fallback {
                self.definitions.templates.insert(template_name.to_string(), template);
                injected = true;
                log::debug!(
                    "Synthesized template for '{}' from WW3D object definitions",
                    template_name
                );
            } else if let Some(model) = missing_model {
                log::debug!(
                    "Falling back for decorative map object template '{}' after unavailable definition model '{}'",
                    template_name,
                    model
                );
            }
        }

        if !injected
            && let Some(fallback_template) =
                Self::build_visual_fallback_template(application_assets.as_deref(), template_name)
        {
            let model_name = fallback_template
                .model_name
                .clone()
                .unwrap_or_else(|| template_name.to_string());
            self.definitions.templates
                .insert(template_name.to_string(), fallback_template);
            if should_spawn_fallback {
                log::warn!(
                    "Injected fallback template for unresolved object '{}' using model '{}'",
                    template_name,
                    model_name
                );
            } else {
                log::debug!(
                    "Injected visual-only fallback template for decorative object '{}' using model '{}'",
                    template_name,
                    model_name
                );
            }
            injected = true;
        }

        if injected {
            self.apply_pending_object_override(template_name);
            self.definitions.template_cache.unresolved_spawn_templates.remove(template_name);
            true
        } else {
            self.definitions.template_cache.unresolved_spawn_templates
                .insert(template_name.to_string());
            false
        }
    }

    pub(super) fn create_object_with_owner(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
    ) -> Option<ObjectId> {
        self.create_object_with_initial_team(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            None,
            None,
        )
    }

    #[cfg(test)]
    /// ScriptActions952 passes the exact resident team into newObject before onCreate.
    pub(crate) fn create_object_on_exact_script_team(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        position: Vec3,
        activate: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> Option<ObjectId> {
        self.create_object_on_exact_script_team_with_effects(
            template,
            controller,
            team_name,
            team_id,
            position,
            activate,
            interpreter,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_object_on_exact_script_team_with_effects(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        position: Vec3,
        activate: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_on_exact_script_team_with_effects_checked(
            template,
            controller,
            team_name,
            team_id,
            position,
            activate,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    pub(crate) fn create_object_on_exact_script_team_with_effects_checked(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        position: Vec3,
        activate: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_on_exact_team_with_purpose_checked(
            template,
            controller,
            position,
            (team_name, team_id, activate),
            FactoryCreationPurpose::AtCreation,
            interpreter,
            ui,
        )
    }

    pub(in crate::game_logic) fn create_object_for_map_placement_with_effects_checked(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_on_exact_team_with_purpose_checked(
            template,
            controller,
            position,
            (team_name, team_id, false),
            FactoryCreationPurpose::MapPlacement,
            None,
            effects,
        )
    }

    pub(in crate::game_logic) fn create_replacement_on_exact_team_with_effects_checked(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        transform: Mat4,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_on_exact_team_with_purpose_checked(
            template,
            controller,
            transform.w_axis.truncate(),
            (team_name, team_id, false),
            FactoryCreationPurpose::Replacement(transform),
            interpreter,
            effects,
        )
    }

    fn create_object_on_exact_team_with_purpose_checked(
        &mut self,
        template: &str,
        controller: u32,
        position: Vec3,
        initial_team: (&str, u32, bool),
        creation_purpose: FactoryCreationPurpose,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(player) = self.roster.players.get(&controller) else {
            return Ok(None);
        };
        let faction = player.team;
        let Some(id) = self.create_object_with_initial_team_and_ui_checked(
            template,
            faction,
            Some(controller),
            position,
            creation_purpose,
            Some(initial_team),
            interpreter,
            ui,
        )?
        else {
            return Ok(None);
        };
        self.apply_cash_bounty_on_object_created(id);
        Ok(Some(id))
    }

    fn create_object_with_initial_team(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        initial_team: Option<(&str, u32, bool)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> Option<ObjectId> {
        self.create_object_with_initial_team_and_ui(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            initial_team,
            interpreter,
            &mut Default::default(),
        )
    }

    pub(super) fn create_object_with_initial_team_and_ui(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        initial_team: Option<(&str, u32, bool)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_with_initial_team_and_ui_checked(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            initial_team,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    pub(super) fn create_object_with_initial_team_and_ui_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        initial_team: Option<(&str, u32, bool)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_with_initial_team_and_ui_birth_checked(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            initial_team,
            interpreter,
            ui,
            None,
        )
    }

    pub(super) fn create_object_with_initial_team_and_ui_birth_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        initial_team: Option<(&str, u32, bool)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        birth_out: Option<&mut Option<(ObjectId, (u64, u64))>>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        // Bind World+Main for Object birth (asset manager / squish / NameKey).
        // Nested with outer create_object wraps is fine (same Arc stack).
        self.with_own_services_mut(|this| {
            this.create_object_with_initial_team_and_ui_birth_checked_inner(
                template_name,
                team,
                owner_player_id,
                position,
                creation_purpose,
                initial_team,
                interpreter,
                ui,
                birth_out,
            )
        })
    }
}
