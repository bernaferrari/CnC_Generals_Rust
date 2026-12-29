//! Core factory creation pipeline orchestrator, post-constructor
//! initialization, placement, and completion finalization.

use super::factory_modules::PreparedFactoryActor;
use super::*;

impl GameLogic {
    pub(super) fn create_object_with_initial_team_and_ui_birth_checked_inner(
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
        if let Some(error) = self.object_retirement_error() {
            return Err(error);
        }
        if owner_player_id.is_some_and(|player_id| {
            self.roster.players.get(&player_id).map(|player| player.team) != Some(team)
        }) {
            return Ok(None);
        }
        // GameLogic.cpp's illegalTemplateNames belongs to its debug spawn-all
        // harness; ordinary creation (OCL, upgrades, scripts) never consults it.
        // Map loading keeps its own filter in map_object_team.

        if !self.ensure_host_spawn_template(template_name) {
            // Do not invent a proxy for an unresolved gameplay or map
            // object.  A visible but wrong faction/condition mesh is
            // less faithful than an explicit unsupported-object miss.
            if Self::should_spawn_fallback_template(template_name) {
                log::warn!(
                    "Skipping unresolved object '{}' because no exact retail W3D is available",
                    template_name
                );
            } else {
                log::debug!(
                    "Skipping unsupported decorative map object template '{}'",
                    template_name
                );
            }
            return Ok(None);
        }

        self.admit_object_client_template(template_name)
            .map_err(|error| {
                generals_sim::GameLogicError::Configuration(format!(
                    "Object '{template_name}' receiving template: {error}"
                ))
            })?;

        let Some(template) = self.definitions.templates.get(template_name).cloned() else {
            log::warn!("Template not found: {}", template_name);
            return Ok(None);
        };
        self.validate_factory_template_and_team(
            &template,
            template_name,
            owner_player_id,
            initial_team,
        )?;
        let (mut object, actor) = self.build_initial_host_object(
            template,
            template_name,
            team,
            owner_player_id,
            creation_purpose,
            initial_team,
        )?;
        let id = actor.id;
        self.install_factory_object_modules(
            &mut object,
            template_name,
            actor.player_template_veterancy,
        );
        let proximity = generals_sim::object::proximity_updates::ObjectProximityUpdates {
            checkpoint: crate::game_logic::host_checkpoint_update::checkpoint_for_template(
                &object.identity.template_name,
                object.sensors.vision.vision_range,
            ),
            enemy_near: crate::game_logic::host_enemy_near::enemy_near_for_template(
                &object.identity.template_name,
                object.sensors.vision.vision_range,
            ),
        };
        let derrick = object.plays(crate::game_logic::Role::OilDerrick);
        let receipt = self.begin_host_object_constructor(object)?;
        if derrick {
            // AutoDepositUpdate.cpp:83-85 starts its clock at construction,
            // including on neutral map structures and before create callbacks.
            self.economy.income.oil_derricks.forget(id);
            self.observe_derrick_owner(id);
        }
        self.objects.replace_proximity_updates(id, proximity);
        // C++ AIUpdateInterface ctor chooses the NORMAL Locomotor set and
        // its current member before any onCreate callback (AIUpdate.cpp:278).
        self.choose_admitted_ai_locomotor(id);
        // Capture the admitted object's birth before any factory/onCreate
        // callback can synchronously remove it and reuse its numeric ID.
        let birth = (
            self.objects
                .get(&id)
                .map(|object| object.display.visual_object_generation)
                .ok_or(generals_sim::GameLogicError::InvalidObject(id.0))?,
            self.view.visual_world_epoch,
        );
        if let Some(birth_out) = birth_out {
            *birth_out = Some((id, birth));
        }
        self.finish_factory_constructor(
            id,
            birth,
            actor.team,
            actor.owner_player_id,
            &receipt,
            interpreter,
            ui,
        )?;
        self.initialize_admitted_factory_object(&actor, birth, template_name, interpreter, ui)?;
        self.place_and_finalize_factory_object(
            &actor,
            birth,
            template_name,
            position,
            creation_purpose,
            interpreter,
            ui,
        )?;
        // Drawable constructor/binding effects have already run at the
        // semantic birth boundary; never queue a second host ambient start.
        self.verify_factory_birth(id, birth)?;
        Ok(Some(id))
    }

    fn initialize_admitted_factory_object(
        &mut self,
        actor: &PreparedFactoryActor,
        birth: (u64, u64),
        template_name: &str,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let id = actor.id;
        // Object.cpp:514 checks the owning Player's flags in the ctor.
        self.update_authored_upgrade_modules_with_effects(id, interpreter, ui)?;
        self.verify_factory_birth(id, birth)?;

        // C++ SupplyWarehouseCreate::onCreate residual — StartingBoxes + manager register.
        self.init_supply_warehouse_create(id);

        // C++ GrantUpgradeCreate::onCreate for map-placed / instant-finished
        // objects (ExemptStatus=UNDER_CONSTRUCTION and not constructing).
        self.apply_grant_upgrade_create_on_create_with_interpreter_and_effects_checked(
            id,
            interpreter,
            ui,
        )?;
        self.verify_factory_birth(id, birth)?;

        self.apply_factory_veterancy_gain_creates(id, birth, actor.owner_player_id, template_name)?;

        // CPP ThingFactory317: attach after all Create callbacks, before
        // initObject's synchronous native Drawable announcement. Coverage
        // remains pending until the original partition update phase.
        if let Some(object) = self.objects.get_mut(&id) {
            self.partition_manager.attach_receiving_object(object);
        }
        // ThingFactory registers the completed constructor/onCreate result
        // with partition before Object::initObject announces its Drawable.
        if !actor.starts_under_construction
            && let Some(object) = self.objects.get_mut(&id)
        {
            object.cache_initial_partition_scalar_payload(&self.partition_manager);
        }
        self.admit_factory_drawable_with_effects(id, ui)?;
        self.verify_factory_birth(id, birth)?;
        self.apply_factory_init_bootstrap_upgrades(
            id,
            template_name,
            actor.team,
            actor.owner_player_id,
        );
        self.verify_factory_birth(id, birth)?;
        self.apply_researched_player_upgrade_to_object_with_interpreter(
            id,
            interpreter,
            ui,
        );
        self.verify_factory_birth(id, birth)?;

        if !actor.starts_under_construction && !self.has_admitted_upgrade_roster(id) {
            // Legacy unadmitted fallback for Upgrade_AmericaAdvancedTraining:
            // admitted templates run ExperienceScalarUpgrade in the ordered mux.
            use crate::game_logic::host_unit_training::{
                UPGRADE_AMERICA_ADVANCED_TRAINING, sciences_include_advanced_training,
            };
            let has_at = actor
                .owner_player_id
                .and_then(|player_id| self.roster.players.get(&player_id))
                .map(|player| {
                    player.has_unlocked_upgrade(UPGRADE_AMERICA_ADVANCED_TRAINING)
                        || sciences_include_advanced_training(&player.unlocked_sciences)
                })
                .unwrap_or(false);
            if has_at
                && let Some(obj) = self.objects.get_mut(&id)
                && !obj.is_kind_of(KindOf::Structure)
                && !obj.has_upgrade_tag(UPGRADE_AMERICA_ADVANCED_TRAINING)
            {
                obj.apply_upgrade_tag(UPGRADE_AMERICA_ADVANCED_TRAINING);
            }
        }

        self.apply_difficulty_bonuses_for_object_with_effects(id, ui);
        self.verify_factory_birth(id, birth)?;
        // C++ Object::initObject (Object.cpp:516-529): after difficulty
        // bonus admission, a controller with active battle plans applies
        // its accumulated bonuses to this new object.
        self.apply_battle_plan_bonuses_for_object(id);
        self.verify_factory_birth(id, birth)?;
        // Object.cpp:560–566 invalidates the census at initObject, before
        // returning the Object to the factory caller for placement.
        if self
            .objects
            .get(&id)
            .is_some_and(Object::affects_script_object_count)
        {
            self.notify_script_object_count_changed(
                interpreter
                    .map(crate::game_logic::ScriptExecution::interpreter)
                    .or_else(|| ui.script_interpreter()),
            )?;
        }
        Ok(())
    }

    /// C++ VeterancyGainCreate.cpp:63-71 uses the controlling player's
    /// science and the receiving object's authored create modules.
    fn apply_factory_veterancy_gain_creates(
        &mut self,
        id: ObjectId,
        birth: (u64, u64),
        owner_player_id: Option<u32>,
        template_name: &str,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_unit_training::{
            normalize_identity, unit_training_level_for_object, veterancy_rank,
        };
        let player = owner_player_id.and_then(|player_id| self.roster.players.get(&player_id));
        let has_controlling_player = player.is_some();
        let sciences: Vec<String> = player
            .map(|player| player.unlocked_sciences.iter().cloned().collect())
            .unwrap_or_default();
        let health_bonus = self.rules.combat_rules.veterancy_health_bonus;
        let grant = self
            .with_object_veterancy_feedback_and_locomotors(
                id,
                |obj, audio, feedback, locomotors| {
                    let mut ini_level = None;
                    for module in &obj.thing().template.upgrades.veterancy_gain_creates {
                        let science_ok = has_controlling_player
                            && match &module.science_required {
                                None => true,
                                Some(sci) => sciences
                                    .iter()
                                    .any(|s| normalize_identity(s) == normalize_identity(sci)),
                            };
                        if science_ok && obj.is_trainable() {
                            let lvl = module.starting_level;
                            if ini_level
                                .map(|best| veterancy_rank(lvl) > veterancy_rank(best))
                                .unwrap_or(true)
                            {
                                ini_level = Some(lvl);
                            }
                        }
                    }
                    if let Some(level) = ini_level {
                        let _ = obj.set_min_veterancy_level_with_health_bonus_table(
                            level,
                            &health_bonus,
                            audio,
                            feedback,
                            locomotors,
                        );
                    } else if obj.thing().template.upgrades.veterancy_gain_creates.is_empty()
                        && obj.is_trainable()
                        && let Some((kind, level)) = unit_training_level_for_object(
                            template_name,
                            obj.authored_weapon_name_for_slot(0),
                            &sciences,
                        )
                        && obj.set_min_veterancy_level_with_health_bonus_table(
                            level,
                            &health_bonus,
                            audio,
                            feedback,
                            locomotors,
                        )
                    {
                        return Some(kind);
                    }
                    None
                },
            )
            .flatten();
        self.verify_factory_birth(id, birth)?;
        if let Some(kind) = grant {
            self.behavior.upgrade_effects.unit_training.record_grant(kind);
        }
        Ok(())
    }

    fn place_and_finalize_factory_object(
        &mut self,
        actor: &PreparedFactoryActor,
        birth: (u64, u64),
        template_name: &str,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let id = actor.id;
        // Factory return-equivalent boundary: caller placement must never
        // become observable during constructor, onCreate or Drawable birth.
        if self.objects.get(&id).is_none() {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Object {id} disappeared during factory initialization"
            )));
        }
        // C++ GameLogic.cpp:487-488 placeObjectAtPosition applies the
        // template PlacementViewAngle before positioning, for both the
        // starting building and the starting units.
        if matches!(
            creation_purpose,
            FactoryCreationPurpose::SkirmishStarter { .. }
        ) && let Some(object) = self.objects.get_mut(&id)
            && let Some(angle) = object.thing().template.placement_view_angle()
        {
            object.set_orientation_with_partition_owner(angle, &mut self.partition_manager);
        }
        let placed = match creation_purpose {
            FactoryCreationPurpose::Replacement(transform) => {
                self.set_owned_object_transform_with_effects(id, transform, self.timing.frame, ui)
            }
            _ => self.set_owned_object_position_with_effects(id, position, self.timing.frame, ui),
        };
        if !placed {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Object {id} disappeared during factory placement"
            )));
        }
        self.verify_factory_birth(id, birth)?;
        self.host_radar_observe_object_position(id);
        if creation_purpose != FactoryCreationPurpose::TerrainBridge
            && generals_sim::bridge_behavior::is_bridge_span_template(template_name)
        {
            let object = self
                .objects
                .get(&id)
                .expect("live factory object after placement");
            let p = object.get_position();
            let half = object.display.selection_radius.max(20.0);
            self.economy.infrastructure.bridge_behavior.register_span(
                object.id,
                glam::Vec3::new(p.x - half, 0.0, p.z - half),
                glam::Vec3::new(p.x + half, 0.0, p.z - half),
                glam::Vec3::new(p.x - half, 0.0, p.z + half),
                glam::Vec3::new(p.x + half, 0.0, p.z + half),
            );
        }

        if !actor.starts_under_construction
            && matches!(
                creation_purpose,
                FactoryCreationPurpose::AtCreation
                    | FactoryCreationPurpose::SpawnBehavior
                    | FactoryCreationPurpose::SkirmishStarter { .. }
            )
        {
            // Ordinary authored placements run BuildComplete in the map loop
            // after authored properties and path layer (GameLogic.cpp:1873–1888).
            self.apply_create_modules_on_build_complete_with_effects_checked(id, interpreter, ui)?;
            self.verify_factory_birth(id, birth)?;
        }

        // The exact-team flag controls activation, not membership: C++
        // ThingFactory::newObject links the object into its receiving team
        // in the constructor even when that team must remain inactive
        // while reinforcement assembly continues.
        self.admit_team_for_host_object_with_effects_checked(
            id,
            interpreter,
            actor.activate_team,
            ui,
        )?;
        self.verify_factory_birth(id, birth)?;

        // The starting-placement caller and ReplaceObjectUpgrade each
        // own their Player notification. Preserve ordinary scoring and
        // footprint admission order for the other creation paths.
        if !matches!(creation_purpose, FactoryCreationPurpose::Replacement(_)) {
            let score_through_factory = !matches!(
                creation_purpose,
                FactoryCreationPurpose::SpawnBehavior
                    | FactoryCreationPurpose::SkirmishStarter { .. }
            );
            if actor.counts_as_unit {
                if score_through_factory {
                    self.record_unit_production(id);
                }
            } else if actor.is_structure && !actor.starts_under_construction {
                if score_through_factory {
                    self.record_structure_completion(id);
                }
                if !matches!(
                    creation_purpose,
                    FactoryCreationPurpose::MapPlacement | FactoryCreationPurpose::TerrainBridge
                ) {
                    self.block_structure_object_path(id);
                }
            }
        }
        if !matches!(
            creation_purpose,
            FactoryCreationPurpose::InstantLineBuild
                | FactoryCreationPurpose::OrdinaryConstruction
                | FactoryCreationPurpose::Reconstruction
                | FactoryCreationPurpose::Replacement(_)
        ) && let Some(obj) = self.objects.get(&id)
            && obj.is_kind_of(KindOf::WalkOnTopOfWall)
        {
            let wall_height = self.pathfind_ai_rules().wall_height;
            self.pathfinding_system
                .add_wall_piece_from_object(obj, wall_height);
        }
        // GameLogic.cpp:510-517, placeObjectAtPosition. The partition
        // search uses a five-unit probe. Only after registration can the
        // pathfinder fit the actual mover and reserve its ground goal.
        // A failed adjustment leaves the original placement intact.
        if matches!(
            creation_purpose,
            FactoryCreationPurpose::SkirmishStarter { .. }
        ) && self.objects.get(&id).is_some_and(|object| {
            object.has_ai_update_interface() && !object.is_kind_of(KindOf::Immobile)
        }) && let Some(adjusted) = self.adjust_starter_destination(id, position)
        {
            self.register_path_goal_on_layer(
                id,
                adjusted,
                generals_sim::pathfinding::PathfindLayerEnum::Ground as u8,
            );
            if !self.set_owned_object_position_with_effects(id, adjusted, self.timing.frame, ui) {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Object {id} disappeared during starting position adjustment"
                )));
            }
        }
        log::debug!(
            "Created object {} ({}) at {:?}",
            id,
            template_name,
            self.objects
                .get(&id)
                .map_or(position, |object| object.get_position())
        );
        Ok(())
    }
}
