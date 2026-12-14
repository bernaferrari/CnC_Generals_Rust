//! One installed-object authored Die traversal. Each world callback ends its
//! bounded Object borrow before the next slot resolves identities again.
use super::*;
use crate::game_logic::native_die_definition::{NativeDieCreate, NativeDieKind, NativeSlowFamily};
use crate::game_logic::object::OnDieInput;
use generals_sim::object_death::{
    ObjectDeathDieModuleFacts, ObjectDeathDieModuleHost, ObjectDeathDieModuleInterface,
};
#[cfg(test)]
#[path = "authored_credit_tests.rs"]
mod credit_tests;
#[cfg(test)]
#[path = "authored_force_tests.rs"]
mod force_tests;

/// Host adapter for the sim-owned authored Die walk. All mutable module
/// effects remain here; generals-sim owns the immutable slot ordering,
/// per-slot fresh fact reads, DieMux admission, completion ordering, and
/// stop-on-missing semantics.
struct AuthoredDieModuleHost<'world, 'script, 'effects> {
    world: &'world mut GameLogic,
    id: ObjectId,
    killer: Option<Team>,
    input: OnDieInput,
    interpreter: Option<crate::game_logic::ScriptExecution<'script>>,
    presentation_effects: &'world mut crate::game_logic::ScriptPresentationEffects<'effects>,
    declarations: Vec<crate::game_logic::native_die_definition::NativeDieDeclaration>,
}

impl<'world, 'script, 'effects> ObjectDeathDieModuleHost
    for AuthoredDieModuleHost<'world, 'script, 'effects>
{
    fn object_death_die_module_count(
        &mut self,
        _object_id: generals_game_domain::primitives::ObjectID,
    ) -> usize {
        self.declarations.len()
    }

    fn object_death_die_module_facts(
        &mut self,
        _object_id: generals_game_domain::primitives::ObjectID,
        ordinal: usize,
    ) -> Option<ObjectDeathDieModuleFacts> {
        let declaration = self.declarations.get(ordinal)?;
        let object = self.world.objects.get(&self.id)?;
        let interface = match &declaration.kind {
            NativeDieKind::Slow {
                family: NativeSlowFamily::Jet(_),
                ..
            } => ObjectDeathDieModuleInterface::JetSlowDeath,
            NativeDieKind::Contain { .. }
                if object.thing().template.contain_module.kind == ContainModuleKind::Parachute =>
            {
                ObjectDeathDieModuleInterface::ParachuteContainOverride
            }
            NativeDieKind::NeutronBlast(_)
            | NativeDieKind::TechBuilding
            | NativeDieKind::Leaflet => ObjectDeathDieModuleInterface::DirectImplementation,
            _ => ObjectDeathDieModuleInterface::DieMux,
        };
        let jet_grounded = matches!(
            &declaration.kind,
            NativeDieKind::Slow {
                family: NativeSlowFamily::Jet(_),
                ..
            }
        ) && self.world.authored_jet_dies_on_ground(object);
        Some(ObjectDeathDieModuleFacts {
            source_index: declaration.source_index,
            interface,
            gate: declaration.gate,
            pending_create: object.native_die_runtime.pending_create
                == Some(declaration.source_index),
            completed: object
                .native_die_runtime
                .completed
                .contains(&declaration.source_index),
            jet_grounded,
            veterancy_level: object.experience.level,
            object_status_bits: object.object_status_mask_for_queries(),
        })
    }

    fn execute_object_death_pending_create(
        &mut self,
        _object_id: generals_game_domain::primitives::ObjectID,
        _ordinal: usize,
    ) -> generals_sim::GameLogicResult<()> {
        self.world
            .apply_pending_create_object_die_with_interpreter_and_effects(
                self.id,
                self.interpreter,
                &mut *self.presentation_effects,
            )
    }

    fn mark_object_death_die_module_completed(
        &mut self,
        _object_id: generals_game_domain::primitives::ObjectID,
        source_index: u32,
    ) {
        if let Some(object) = self.world.objects.get_mut(&self.id) {
            object.native_die_runtime.completed.insert(source_index);
        }
    }

    fn execute_object_death_die_module_effect(
        &mut self,
        _object_id: generals_game_domain::primitives::ObjectID,
        ordinal: usize,
        facts: ObjectDeathDieModuleFacts,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(declaration) = self.declarations.get(ordinal) else {
            return Ok(());
        };
        self.world.execute_authored_die_module_effect_with_effects(
            self.id,
            self.killer,
            self.input,
            self.interpreter,
            declaration,
            facts,
            &self.declarations,
            &mut *self.presentation_effects,
        )
    }
}

impl GameLogic {
    /// Run the authored object-overload OCL at its synchronous Die callback.
    pub(super) fn execute_receiving_die_ocl_with_effects(
        &mut self,
        id: ObjectId,
        damage_dealer: Option<ObjectId>,
        config: &NativeDieCreate,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // C++ CreateObjectDie.cpp:76-78 passes findObjectByID(damageInfo->in.m_sourceID)
        // directly from the killing DamageInfo (NULL on scripted kill()), not stale last_damage_source.
        let outcome = self.execute_receiving_object_ocl_with_secondary(
            &config.ocl_name,
            id,
            damage_dealer,
            interpreter,
            presentation_effects,
        );
        if let Some(error) = outcome.error {
            return Err(error);
        }
        if config.transfer_previous_health {
            // C++ ObjectCreationList::create returns the first created object
            // (the PutInContainer container when present, otherwise the first
            // child). Do not fall through to a child if that first birth died.
            if let Some(&(first, (generation, epoch))) = outcome.created.first()
                && self.spawn_identity_matches(first, generation, epoch)
            {
                // C++ create returns the first created object after every
                // nugget has run. Re-read the dying Body after synchronous
                // creation callbacks, then transfer only to that first Object.
                let transfer = self.objects.get(&id).map(|object| {
                    (
                        object.health.maximum.max(object.max_health).max(1.0),
                        object.previous_health,
                        object.subdual_damage.max(0.0),
                        object.last_damage_source,
                    )
                });
                let Some((maximum, previous, subdual, source)) = transfer else {
                    return Ok(());
                };
                self.apply_death_transfer_damage_with_effects(
                    &first,
                    subdual,
                    (maximum - previous).max(0.0),
                    source,
                    presentation_effects,
                )?;
                let _ = self.transfer_attack(id, first);
            }
        }
        Ok(())
    }

    pub(super) fn run_authored_die_modules(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: OnDieInput,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> generals_sim::GameLogicResult<()> {
        self.run_authored_die_modules_with_effects(
            id,
            killer,
            input,
            interpreter,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(super) fn run_authored_die_modules_with_effects(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: OnDieInput,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Immutable receiving declarations, operation-local owned loan. There
        // is no per-object second order or active-world content discovery.
        let declarations = self
            .objects
            .get(&id)
            .and_then(|object| object.thing().template.native_die_declarations.clone())
            .unwrap_or_default();
        let mut host = AuthoredDieModuleHost {
            world: self,
            id,
            killer,
            input,
            interpreter,
            presentation_effects,
            declarations: declarations.to_vec(),
        };
        generals_sim::object_death::execute_object_death_die_modules(
            &mut host,
            id.0,
            input.death_type.ordinal(),
        )?;
        // Object-owned postlude remains distinct from authored module effects.
        self.admit_object_drawable_deselection(id);
        self.assault_transport_give_final_orders(id);
        self.drop_jet_targeters_on_attack_exit(id);
        self.stop_move_loop_sound(id);
        self.stop_ambient_sound(id);
        self.cancel_dock_reservation(id);
        if let Some(object) = self.objects.get_mut(&id) {
            // Partition scalar retirement belongs to the later sim-owned onDie
            // partition maintenance phase.
            if let Some(bone_fx) = object.bone_fx_damage.as_mut() {
                bone_fx.stop_all_bone_fx_with_owner(presentation_effects);
            }
        }
        // Only explicit authored deletion owns removal. Keep/Slow alone do
        // not synthesize DestroyDie. Empty effective content is retained too.
        Ok(())
    }

    /// Execute one admitted authored module. Admission and completion ordering
    /// are owned by generals-sim; every effect inside the match remains a Main
    /// host mutation because these modules interleave object lifecycle, FX,
    /// scripts, weapons, AI state, randomness, physics, and presentation.
    fn execute_authored_die_module_effect_with_effects(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: OnDieInput,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        declaration: &crate::game_logic::native_die_definition::NativeDieDeclaration,
        facts: ObjectDeathDieModuleFacts,
        declarations: &[crate::game_logic::native_die_definition::NativeDieDeclaration],
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let grounded_jet = match &declaration.kind {
            NativeDieKind::Slow {
                family: NativeSlowFamily::Jet(jet),
                ..
            } if facts.jet_grounded => Some(jet.as_ref()),
            _ => None,
        };
        match &declaration.kind {
            NativeDieKind::Fx(fx) => self.run_authored_fx_die_with_effects(
                id,
                input.source,
                &mut fx.configuration(),
                presentation_effects,
            ),
            NativeDieKind::Create { config } => {
                if let Some(config) = config {
                    self.execute_receiving_die_ocl_with_effects(
                        id,
                        input.source,
                        config,
                        interpreter,
                        presentation_effects,
                    )?;
                }
            }
            NativeDieKind::Crate { names } => self.drop_authored_crates_with_effects(
                id,
                input.source,
                names,
                interpreter,
                presentation_effects,
            )?,
            NativeDieKind::Crush => {
                let crusher = input
                    .source
                    .and_then(|source| self.objects.get(&source))
                    .map(|source| {
                        let p = source.get_position();
                        (p.x, p.z)
                    });
                if let Some(object) = self.objects.get_mut(&id) {
                    object.fire_crush_die_from_input(input.damage_type, crusher);
                }
            }
            NativeDieKind::TechBuilding => {
                self.neutralize_dead_tech_building(id, presentation_effects)?;
            }
            NativeDieKind::Leaflet => {
                self.apply_leaflet_drop_die_with_effects(id, presentation_effects);
            }
            // KeepObjectDie::onDie is an applicability-only no-op. It
            // neither requests deletion nor prevents a later DestroyDie.
            NativeDieKind::Keep => {}
            // MinefieldBehavior::onDie requests direct deletion only;
            // its damage callback already performed any virtual blasts.
            NativeDieKind::Minefield => {
                self.destroy_object_with_effects(id, presentation_effects)?;
            }
            NativeDieKind::NeutronBlast(definition) => {
                self.run_authored_neutron_blast(id, *definition, presentation_effects)?;
            }
            NativeDieKind::Destroy => {
                self.request_object_destruction_with_effects(id, killer, presentation_effects)?;
            }
            NativeDieKind::Instant {
                config: ini,
                creations,
            } => {
                let Some(object) = self.objects.get(&id) else {
                    return Ok(());
                };
                if ini.required_under_construction && !object.status.under_construction {
                    return Ok(());
                }
                if !self.admit_authored_death_ai(id) {
                    return Ok(());
                }
                // Select immediately before each effect: an earlier
                // callback may consume the same session random stream.
                if let Some(fx) = self.choose_authored_die_entry(&ini.fx) {
                    self.run_authored_named_die_fx_with_effects(
                        id,
                        None,
                        &fx,
                        true,
                        presentation_effects,
                    );
                }
                if let Some(ocl) = self.choose_authored_die_entry(&ini.ocls) {
                    if let Some(config) = ini
                        .ocls
                        .iter()
                        .position(|name| name == &ocl)
                        .and_then(|index| creations.get(index))
                        .and_then(Option::as_ref)
                    {
                        self.execute_receiving_die_ocl_with_effects(
                            id,
                            input.source,
                            config,
                            interpreter,
                            presentation_effects,
                        )?;
                    }
                }
                if let Some(weapon) = self.choose_authored_die_entry(&ini.weapons) {
                    let spec = crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadEphemeralWeaponSpec {
                            module_source_index: declaration.source_index as u32,
                            weapon_template_name: weapon,
                            weapon_slot: crate::game_logic::host_temporary_weapon_behavior::TemporaryWeaponSlot::Primary,
                        };
                    self.create_and_fire_temp_weapon_with_effects(id, &spec, presentation_effects)?;
                }
                self.request_object_destruction_with_effects(id, killer, presentation_effects)?;
            }
            NativeDieKind::Slow { .. } => {
                if let Some(jet) = grounded_jet {
                    self.run_authored_jet_ground_death(
                        id,
                        killer,
                        jet,
                        interpreter,
                        presentation_effects,
                    )?;
                    return Ok(());
                }
                if !self.admit_authored_death_ai(id) {
                    return Ok(());
                }
                let Some((source_index, family, config)) =
                    self.choose_authored_slow_death(id, input, &declarations)
                else {
                    return Ok(());
                };
                if !self.begin_authored_slow_death_base(
                    id,
                    source_index,
                    config,
                    family.base(),
                    interpreter,
                    presentation_effects,
                )? {
                    return Ok(());
                }
                // Weighted dispatch calls beginSlowDeath on the selected slot.
                match family {
                    NativeSlowFamily::Ordinary(_) => {}
                    NativeSlowFamily::Jet(jet) => self.begin_authored_jet_slow_death(
                        id,
                        jet,
                        interpreter,
                        presentation_effects,
                    )?,
                    NativeSlowFamily::Helicopter(helicopter) => self
                        .begin_authored_helicopter_slow_death(
                            id,
                            helicopter,
                            presentation_effects,
                        )?,
                }
            }
            NativeDieKind::Topple | NativeDieKind::Collapse => {
                if let Some(object) = self.objects.get_mut(&id) {
                    if object.has_ai_update_interface() {
                        object.native_die_runtime.ai_dead = true;
                    }
                }
                self.try_begin_structure_die_with_override_with_effects(
                    id,
                    input.source,
                    interpreter,
                    Some(matches!(&declaration.kind, NativeDieKind::Collapse)),
                    presentation_effects,
                );
            }
            NativeDieKind::DeadWeapon => {
                self.execute_temporary_weapon_die_slot_with_effects(
                    id,
                    declaration.source_index as usize,
                    input.death_type,
                    presentation_effects,
                )?;
            }
            NativeDieKind::Production => {
                self.cancel_all_production(id);
            }
            NativeDieKind::Completion { .. } => {
                self.maybe_notify_special_power_completion(id, presentation_effects)
            }
            NativeDieKind::Dam => self.maybe_apply_dam_die(id),
            NativeDieKind::Pilot {
                ground_creation_list,
                air_creation_list,
            } => {
                self.run_receiving_eject_pilot_with_effects(
                    id,
                    ground_creation_list.as_deref(),
                    air_creation_list.as_deref(),
                    input.source,
                    interpreter,
                    presentation_effects,
                )?;
            }
            NativeDieKind::Spawn => {
                self.apply_spawned_require_spawner_on_die_with_effects(
                    id,
                    input.death_type,
                    presentation_effects,
                )?;
            }
            NativeDieKind::Upgrade { upgrade_to_remove } => {
                self.apply_authored_upgrade_die(id, upgrade_to_remove)
            }
            NativeDieKind::Rebuild => {
                let _ = self.maybe_spawn_rebuild_hole_with_effects(id, presentation_effects);
            }
            NativeDieKind::Contain { overlord } => {
                if *overlord {
                    let redirected = self.redirected_containment_owner(id);
                    if redirected != id {
                        if let Some(object) = self.objects.get_mut(&id) {
                            object.overlord_redirection_active = false;
                        }
                        self.apply_owned_kill_with_effects(
                            redirected,
                            crate::game_logic::combat::DamageType::Unresistable,
                            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                            presentation_effects,
                        )?;
                        self.remove_direct_contained_child_with_effects(
                            id,
                            redirected,
                            presentation_effects,
                        )?;
                    }
                }
                self.complete_installed_containment_death_with_effects(
                    id,
                    killer,
                    Some(input),
                    presentation_effects,
                )?;
            }
            NativeDieKind::Parking => {
                self.kill_all_parked_units_with_effects(id, presentation_effects)?;
            }
            NativeDieKind::Bridge => {
                let deletion_queued = self.objects_to_destroy.iter().any(|event| event.id == id);
                if let Some(object) = self.objects.get_mut(&id) {
                    object.convert_bridge_to_rubble_husk_with_removal(self.frame, deletion_queued);
                }
                self.apply_owned_bridge_death_links_with_effects(id, presentation_effects);
            }
        }

        Ok(())
    }

    fn neutralize_dead_tech_building(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(());
        };
        // TechBuildingBehavior.cpp:98–108: the retained building must release
        // the old controller's bonuses through ordinary Object::setTeam.
        object.set_captured_model_condition(false);
        let neutral_team = self
            .players
            .values()
            .filter(|player| player.is_reserved_neutral())
            .map(|player| player.id)
            .min()
            .and_then(|neutral| self.host_default_team_id(neutral))
            .ok_or_else(|| {
                generals_sim::GameLogicError::Configuration(
                    "TechBuildingBehavior requires the receiving Neutral default Team".into(),
                )
            })?;
        if !self.set_host_object_team_with_effects(id, neutral_team, effects)? {
            return Err(generals_sim::GameLogicError::Configuration(
                "TechBuildingBehavior could not enter the receiving Neutral default Team".into(),
            ));
        }
        Ok(())
    }

    fn choose_authored_die_entry(&self, names: &[String]) -> Option<String> {
        if names.is_empty() {
            None
        } else {
            Some(names[self.logic_random.next_u32() as usize % names.len()].clone())
        }
    }

    fn admit_authored_death_ai(&mut self, id: ObjectId) -> bool {
        let Some(object) = self.objects.get_mut(&id) else {
            return false;
        };
        if object.has_ai_update_interface() {
            if object.native_die_runtime.ai_dead {
                return false;
            }
            object.native_die_runtime.ai_dead = true;
            object.set_ai_state(
                AIState::Idle,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            object.target = None;
        }
        true
    }

    fn run_authored_fx_die(
        &mut self,
        id: ObjectId,
        source: Option<ObjectId>,
        config: &mut crate::game_logic::host_fx_list_die::HostFxListDieData,
    ) {
        self.run_authored_fx_die_with_effects(
            id,
            source,
            config,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    fn run_authored_fx_die_with_effects(
        &mut self,
        id: ObjectId,
        source: Option<ObjectId>,
        config: &mut crate::game_logic::host_fx_list_die::HostFxListDieData,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();

        #[cfg(feature = "game_client")]
        {
            let player = self.local_player_id();
            let secondary = source
                .and_then(|source| self.objects.get(&source))
                .map(|object| {
                    Self::observe_host_fx_object(object, player, self.world_services.shroud())
                });
            let player_upgrades: Vec<String> = self
                .objects
                .get(&id)
                .and_then(|o| o.owner_player_id)
                .and_then(|pid| self.players.get(&pid))
                .map(|p| p.completed_upgrades.iter().cloned().collect())
                .unwrap_or_default();
            Self::with_object_fx_services(
                &mut self.session_view,
                &mut self.queued_audio_events,
                player,
                self.world_services.shroud(),
                presentation_effects,
                &fx_operation_environment,
                self.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.logic_random,
                |view| {
                    if let Some(object) = self.objects.get_mut(&id) {
                        object.fire_fx_list_die_config_with_player_upgrades(
                            config,
                            &player_upgrades,
                            &mut |name, object, at_object| {
                                if at_object {
                                    let primary = Self::observe_host_fx_object(
                                        object,
                                        player,
                                        self.world_services.shroud(),
                                    );
                                    Self::dispatch_fx_list_at_object_with_view(
                                        name,
                                        object,
                                        secondary.as_ref(),
                                        view,
                                    )
                                } else {
                                    Self::dispatch_fx_list_at_position_with_view(
                                        name,
                                        object.get_position(),
                                        None,
                                        0.0,
                                        0.0,
                                        None,
                                        view,
                                    )
                                }
                            },
                        );
                    }
                },
            );
        }
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();
        #[cfg(not(feature = "game_client"))]
        {
            let viewer = self.local_player_id();
            let player_upgrades: Vec<String> = self
                .objects
                .get(&id)
                .and_then(|o| o.owner_player_id)
                .and_then(|pid| self.players.get(&pid))
                .map(|p| p.completed_upgrades.iter().cloned().collect())
                .unwrap_or_default();
            if let Some(object) = self.objects.get_mut(&id) {
                object.fire_fx_list_die_config_with_player_upgrades(
                    config,
                    &player_upgrades,
                    &mut |name, object, at_object| {
                    crate::game_logic::host_fx_list_dispatch::queue_detached_phase_fx(
                        name,
                        object,
                        at_object,
                        viewer,
                        self.world_services.shroud(),
                        &self.world_services.common().ini.fx_list,
                        &mut self.queued_audio_events,
                    )
                });
            }
        }
    }

    fn run_authored_named_die_fx(
        &mut self,
        id: ObjectId,
        source: Option<ObjectId>,
        name: &str,
        at_object: bool,
    ) {
        self.run_authored_named_die_fx_with_effects(
            id,
            source,
            name,
            at_object,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    fn run_authored_named_die_fx_with_effects(
        &mut self,
        id: ObjectId,
        source: Option<ObjectId>,
        name: &str,
        at_object: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let mut config = crate::game_logic::host_fx_list_die::HostFxListDieData::with_fx(name);
        config.orient_to_object = at_object;
        self.run_authored_fx_die_with_effects(id, source, &mut config, presentation_effects);
    }
}
