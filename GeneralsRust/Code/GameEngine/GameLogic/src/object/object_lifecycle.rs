//! Split-out inherent `lifecycle (construct, destroy, identity, team, death)` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ObjectAssembly {
    Compatibility,
    Detached,
    CoreRestore,
}

/// Constructor registrations owned by a detached compatibility harness catalog.
/// This catalog is explicit local state: it never initializes or reads the
/// published CommonServices module factory.
pub(super) fn configure_harness_module_catalog(
    catalog: &mut game_engine::common::thing::module_factory::ModuleFactory,
) -> Result<(), String> {
    crate::contain_module_overrides::register_module_overrides(catalog)?;
    crate::contain_module_overrides::register_inert_auto_heal(catalog)
}

/// Synchronous access to the same object during deletion. The GameLogic path
/// releases its object guard before callbacks that resolve their owner.
pub(crate) enum DeleteOwner<'a> {
    Borrowed(&'a mut Object),
    Handle(&'a Arc<RwLock<Object>>),
}

impl DeleteOwner<'_> {
    pub(crate) fn with_ref<R>(&self, operation: impl FnOnce(&Object) -> R) -> Option<R> {
        match self {
            Self::Borrowed(object) => Some(operation(object)),
            Self::Handle(handle) => handle.read().ok().map(|object| operation(&object)),
        }
    }

    pub(crate) fn with_mut<R>(&mut self, operation: impl FnOnce(&mut Object) -> R) -> Option<R> {
        match self {
            Self::Borrowed(object) => Some(operation(object)),
            Self::Handle(handle) => handle.write().ok().map(|mut object| operation(&mut object)),
        }
    }
}

fn release_destroy_container(owner: &mut DeleteOwner<'_>) {
    let Some((object_id, Some(container_id))) =
        owner.with_mut(|object| (object.id, object.get_container_id()))
    else {
        return;
    };
    let _ = crate::object::registry::OBJECT_REGISTRY.with_object(container_id, |container| {
        if let Some(contain) = container.get_contain() {
            if let Ok(mut contain) = contain.lock() {
                let _ = contain.release_object(object_id);
            }
        }
    });
    owner.with_mut(|object| {
        let _ = object.on_removed_from(container_id);
    });
}

fn notify_deleted_module(
    module: &mut dyn engine_module::Module,
    owner: &mut DeleteOwner<'_>,
    services: Option<&mut (dyn super::ObjectDeletionServices + '_)>,
) {
    if let Some(upgrade) = radar_upgrade_mut(module) {
        owner.with_mut(|object| upgrade.on_delete(object));
    } else if let Some(upgrade) = power_plant_upgrade_mut(module) {
        owner.with_mut(|object| {
            crate::modules::UpgradeModuleInterface::on_delete(upgrade, object)
        });
    } else if let Some(upgrade) = cost_modifier_upgrade_mut(module) {
        owner.with_mut(|object| {
            crate::modules::UpgradeModuleInterface::on_delete(upgrade, object)
        });
    }
    if let Some(battle_plan) = module
        .as_any_mut()
        .downcast_mut::<crate::object::behavior::battle_plan_update::BattlePlanUpdateModule>(
    ) {
        owner.with_mut(|object| battle_plan.on_delete_with_owner(object, services));
    } else {
        module.on_delete();
    }
}

impl Object {
    pub(super) fn disabled_tint_exceptions() -> DisabledMaskType {
        let mut exceptions = DisabledMaskType::none();
        exceptions.set_disabled(DisabledType::Held);
        exceptions.set_disabled(DisabledType::DisabledScriptDisabled);
        exceptions.set_disabled(DisabledType::DisabledUnmanned);
        exceptions
    }

    pub(super) fn flags_requiring_disabled_tint(flags: DisabledMaskType) -> DisabledMaskType {
        flags.difference(Self::disabled_tint_exceptions())
    }

    /// Creates a new Object instance with no predetermined ID.
    pub fn new(
        thing_template: Arc<dyn ThingTemplate>,
        object_status_mask: ObjectStatusMaskType,
        team: Option<Arc<RwLock<Team>>>,
    ) -> Result<Arc<RwLock<Self>>, Box<dyn std::error::Error + Send + Sync>> {
        Self::new_with_id(thing_template, INVALID_ID, object_status_mask, team)
    }

    /// Creates a new Object instance with a specified object ID.
    pub fn new_with_id(
        thing_template: Arc<dyn ThingTemplate>,
        object_id: ObjectID,
        object_status_mask: ObjectStatusMaskType,
        team: Option<Arc<RwLock<Team>>>,
    ) -> Result<Arc<RwLock<Self>>, Box<dyn std::error::Error + Send + Sync>> {
        Self::new_with_id_preparing_ai(thing_template, object_id, object_status_mask, team, false, None, None)
    }

    /// Compatibility construction against an explicit harness module catalog.
    /// Tests use this when their probe constructor is not part of the standard
    /// GameLogic registration set; the catalog remains call-local ownership.
    #[cfg(any(test, feature = "test-ambient-services"))]
    pub fn new_with_id_and_module_catalog(
        thing_template: Arc<dyn ThingTemplate>,
        object_id: ObjectID,
        object_status_mask: ObjectStatusMaskType,
        team: Option<Arc<RwLock<Team>>>,
        module_factory: &game_engine::common::thing::module_factory::ModuleFactory,
    ) -> Result<Arc<RwLock<Self>>, Box<dyn std::error::Error + Send + Sync>> {
        Self::new_with_id_admission(
            thing_template,
            object_id,
            object_status_mask,
            team,
            false,
            ObjectAssembly::Compatibility,
            None,
            None,
            Some(module_factory),
            None,
            None,
            None,
            None,
            None,
        )
    }

    /// Factory units prepare their exact AI after module installation and before
    /// onObjectCreated. Direct Object construction keeps its existing policy.
    pub(super) fn new_with_id_preparing_ai(
        thing_template: Arc<dyn ThingTemplate>,
        object_id: ObjectID,
        object_status_mask: ObjectStatusMaskType,
        team: Option<Arc<RwLock<Team>>>,
        prepare_unit_ai: bool,
        cave_system: Option<crate::object::ObjectWorld>,
        owner_roster: Option<Arc<RwLock<crate::player::PlayerList>>>,
    ) -> Result<Arc<RwLock<Self>>, Box<dyn std::error::Error + Send + Sync>> {
        Self::new_with_id_admission(
            thing_template,
            object_id,
            object_status_mask,
            team,
            prepare_unit_ai,
            ObjectAssembly::Compatibility,
            None,
            None,
            None,
            cave_system,
            owner_roster,
            None,
            None,
            None,
        )
    }

    /// Assemble the same installed modules/cache without ambient publication.
    /// Native onCreate/admission services are a separate explicit phase.
    #[cfg(test)]
    pub(super) fn new_unpublished_preparing_ai(
        thing_template: Arc<dyn ThingTemplate>,
        object_id: ObjectID,
        object_status_mask: ObjectStatusMaskType,
        team: Option<Arc<RwLock<Team>>>,
        prepare_unit_ai: bool,
        cave_system: Option<crate::object::ObjectWorld>,
        owner_roster: Option<Arc<RwLock<crate::player::PlayerList>>>,
    ) -> Result<Arc<RwLock<Self>>, Box<dyn std::error::Error + Send + Sync>> {
        Self::new_with_id_admission(
            thing_template,
            object_id,
            object_status_mask,
            team,
            prepare_unit_ai,
            ObjectAssembly::Detached,
            None,
            None,
            None,
            cave_system,
            owner_roster,
            None,
            None,
            None,
        )
    }

    pub(super) fn new_with_id_admission(
        thing_template: Arc<dyn ThingTemplate>,
        object_id: ObjectID,
        object_status_mask: ObjectStatusMaskType,
        team: Option<Arc<RwLock<Team>>>,
        prepare_unit_ai: bool,
        assembly: ObjectAssembly,
        lookup: Option<&mut crate::locomotor::LocomotorTemplateLookup<'_>>,
        body_definitions: Option<Arc<crate::object::body::active_body::BodyDefinitionCatalog>>,
        module_factory: Option<&game_engine::common::thing::module_factory::ModuleFactory>,
        cave_system: Option<crate::object::ObjectWorld>,
        owner_roster: Option<Arc<RwLock<crate::player::PlayerList>>>,
        module_birth_frame: Option<u32>,
        repulsors_enabled: Option<bool>,
        caves: Option<&mut crate::system::cave_system::CaveSystem>,
    ) -> Result<Arc<RwLock<Self>>, Box<dyn std::error::Error + Send + Sync>> {
        // set_team runs on the still-unshared object: registration below is
        // what publishes the id, so the previous uniquely-owned write guard
        // spelled a lock that protected nothing.
        let publish = assembly == ObjectAssembly::Compatibility;
        let mut obj = Self::new_raw(
            thing_template.clone(),
            object_id,
            object_status_mask,
            if assembly == ObjectAssembly::Detached {
                team.clone()
            } else {
                None
            },
        );
        let constructor_template = obj.thing_template.clone();
        obj.owner_roster = owner_roster.as_ref().map(Arc::downgrade);
        obj.owner_world = cave_system.as_ref().map(|world| world.world().clone());
        obj.ambient_lifecycle_admitted = publish;
        match assembly {
            ObjectAssembly::Compatibility => obj.set_team(team)?,
            ObjectAssembly::CoreRestore => {
                let players = owner_roster
                    .as_ref()
                    .ok_or("restoring Object has no player roster")?;
                let players = players
                    .read()
                    .map_err(|_| "restoring Object's roster is poisoned")?;
                obj.set_team_with_player_list_and_owner_services(team, &players, None, None)?;
            }
            ObjectAssembly::Detached => {}
        }

        // THREAD: register_object below publishes this handle by id through
        // OBJECT_REGISTRY and the legacy registry; the outer RwLock is that
        // shared-object contract, not file-owned state.
        let object_arc = Arc::new(RwLock::new(obj));

        if publish && object_id != INVALID_ID {
            OBJECT_REGISTRY.register_object(object_id, &object_arc);
            register_legacy_object(&object_arc);
        }

        // Legacy convenience constructors own their recipe at the call
        // boundary. Supplied native births/restores borrow the actual receiving
        // catalog; module assembly never selects another catalog. Production
        // ThingFactory birth reaches this constructor through an ObjectFactory
        // catalog, so a missing catalog here is harness-only.
        let local_catalog = if module_factory.is_none() {
            let mut catalog = game_engine::common::thing::module_factory::ModuleFactory::new();
            configure_harness_module_catalog(&mut catalog)?;
            for entry in constructor_template.get_behavior_module_info() {
                catalog.add_module_internal(
                    None,
                    None,
                    engine_module::ModuleType::Behavior,
                    &entry.name,
                    entry.interface_flags(),
                );
            }
            Some(catalog)
        } else {
            None
        };
        if let Err(err) = Self::init_modules_preparing_ai_with_lookup(
            &object_arc,
            constructor_template.as_ref(),
            prepare_unit_ai,
            lookup,
            body_definitions.as_ref(),
            module_factory.or(local_catalog.as_ref()),
            cave_system,
            module_birth_frame,
            repulsors_enabled,
            caves,
        ) {
            if publish && object_id != INVALID_ID {
                OBJECT_REGISTRY.unregister_object(object_id);
                unregister_legacy_object(object_id);
            }
            return Err(err);
        }

        Ok(object_arc)
    }

    /// Creates a raw Object instance (internal use)
    pub fn new_raw(
        thing_template: Arc<dyn ThingTemplate>,
        object_id: ObjectID,
        object_status_mask: ObjectStatusMaskType,
        team: Option<Arc<RwLock<Team>>>,
    ) -> Self {
        // Detached construction retains the explicit identity without admitting
        // membership, publishing an object, or running team transfer callbacks.
        let team_id = team
            .as_ref()
            .and_then(|team| team.read().ok().map(|team| team.get_id()));
        let geometry_info = thing_template.get_template_geometry_info();
        let thing_template = thing_template.constructor_final_override().unwrap_or(thing_template);
        let transform_matrix = Matrix3D::from_translation(geometry_info.position)
            * Matrix3D::from_rotation_z(geometry_info.angle);
        Self {
            id: object_id,
            producer_id: INVALID_ID,
            cached_main_turret_yaw: 0.0,
            cached_main_turret_pitch: 0.0,
            cached_main_turret_valid: false,
            ai_fire_attack_ok: true,
            ai_fire_turrets_linked: false,
            ai_fire_has_primary: false,
            ai_fire_has_secondary: false,
            ai_fire_primary_enabled: false,
            ai_fire_secondary_enabled: false,
            ai_fire_current_victim: None,
            ai_fire_original_victim_pos: None,
            ai_fire_last_command_source: crate::common::CommandSourceType::FromAi,
            ai_fire_mood_value: 0,
            ai_fire_pending_victim: None,
            ai_fire_which_turret: crate::common::TurretType::Invalid,
            ai_fire_primary_turn_rate: 0.0,
            ai_fire_secondary_turn_rate: 0.0,
            ai_pending_desired_speed: None,
            ai_fire_state_id: None,
            ai_fire_mood_target: None,
            ai_fire_ground_movement: false,
            ai_fire_can_turn_in_place: false,
            ai_fire_is_idle: false,
            ai_fire_ultra_accurate: false,
            ai_fire_next_mood_check: 0,
            ai_fire_idle_mood_adjust: 0,
            ai_fire_crate_id: crate::common::INVALID_ID,
            ai_fire_idle_attack_target: None,
            ai_pending_move_crate: None,
            ai_pending_attack_id: None,
            ai_pending_attack_move: None,
            ai_pending_attack_follow_waypoint: None,
            ai_pending_attack_follow_as_team: false,
            ai_pending_state_id: None,
            ai_pending_clear_guard_target: false,
            ai_pending_wake_path: false,
            ai_pending_clear_move_out: false,
            ai_fire_locomotor_speed: 0.0,
            ai_fire_blocked_and_stuck: false,
            ai_fire_has_path_destination: false,
            ai_fire_path_destination: None,
            ai_fire_loco_appearance: None,
            ai_pending_ending_move: false,
            ai_fire_is_moving: false,
            ai_fire_waypoint_queue_empty: true,
            ai_pending_completed_waypoint: None,
            ai_pending_precise_z: None,
            ai_pending_goal_path_index: None,
            ai_fire_in_rappel: false,
            ai_pending_combat_drop: false,
            ai_pending_hack: false,
            ai_pending_hack_source: crate::common::CommandSourceType::FromAi,
            ai_pending_idle: false,
            ai_pending_idle_source: crate::common::CommandSourceType::FromAi,
            ai_pending_exit: None,
            ai_pending_exit_source: crate::common::CommandSourceType::FromAi,
            ai_pending_exit_obj: None,
            ai_pending_produced_exits: Vec::new(),
            ai_fire_hacking: false,
            ai_fire_hack_known: false,
            ai_fire_combat_drop: false,
            ai_fire_desired_speed: 0.0,
            ai_pending_rappel: false,
            ai_pending_follow_pos: None,
            ai_pending_heal: None,
            ai_pending_evacuate: false,
            ai_pending_rappel_obj: None,
            ai_pending_rappel_pos: None,
            ai_pending_combat_drop_obj: None,
            ai_pending_combat_drop_pos: None,
            ai_fire_has_path: false,
            ai_fire_waiting_for_path: false,
            ai_pending_path_goal: None,
            ai_pending_ignore_id: None,
            ai_pending_path_extra: None,
            ai_pending_attack_path: None,
            ai_pending_original_victim_pos: None,
            ai_pending_clear_victim: false,
            ai_pending_clear_goal: false,
            ai_pending_set_victim: None,
            ai_pending_path_through_units: None,
            ai_pending_allow_invalid_position: None,
            ai_pending_goal_id: None,
            ai_pending_reset_mood: false,
            ai_pending_victim_dead: false,
            ai_pending_destroy_path: false,
            ai_pending_clear_ignore: false,
            ai_pending_goal_orientation: None,
            ai_pending_goal_position: None,
            ai_pending_goal_none: false,
            ai_pending_turret_objects: Vec::new(),
            ai_pending_turret_positions: Vec::new(),
            builder_id: INVALID_ID,
            name: AsciiString::new(),
            thing_template: Arc::clone(&thing_template),

            next_object_id: None,
            prev_object_id: None,

            status: object_status_mask,
            private_status: 0,
            script_status: 0,

            transform_matrix,
            geometry_info,
            health_box_offset: Coord3D::new(0.0, 0.0, 0.0),
            i_pos: ICoord3D::ZERO,

            team_id,
            team_pin: team,
            owner_roster: None,
            owner_world: None,
            original_team_name: AsciiString::new(),
            indicator_color: Color::default(),

            behaviors: Vec::new(),
            modules: Vec::new(),
            body_module_handles: Vec::new(),
            die_module_handles: Vec::new(),
            update_module_handles: Vec::new(),
            update_module_registrations: Vec::new(),
            collide_module_handles: Vec::new(),
            contain_module_handles: Vec::new(),
            upgrade_module_handles: Vec::new(),
            body: None,
            contain: None,
            stealth: None,
            ai: None,
            physics: None,

            repulsor_helper: None,
            smc_helper: None,
            ws_helper: None,
            defection_helper: None,
            status_damage_helper: None,
            subdual_damage_helper: None,
            temp_weapon_bonus_helper: None,
            firing_tracker: None,
            held_helper: None,

            partition_data: Some(Box::new(PartitionData::new())),
            radar_data: None,

            partition_last_look: SightingInfo::new(),
            partition_reveal_all_last_look: SightingInfo::new(),
            partition_last_shroud: SightingInfo::new(),
            partition_last_threat: SightingInfo::new(),
            partition_last_value: SightingInfo::new(),
            vision_spied_by: [0; MAX_PLAYER_COUNT],
            vision_spied_mask: PlayerMaskType::none(),
            vision_range: thing_template.calc_vision_range(),
            shroud_clearing_range: {
                let range = thing_template.calc_shroud_clearing_range();
                if range < 0.0 {
                    thing_template.calc_vision_range()
                } else {
                    range
                }
            },
            shroud_range: 0.0,

            contained_by_id: INVALID_ID,
            contained_by_frame: 0,
            is_transporting: false,

            construction_percent: CONSTRUCTION_COMPLETE,
            object_upgrades_completed: UpgradeMaskType::none(),

            group_id: None,
            experience_tracker: None,
            captured: false,
            veterancy_level: VeterancyLevel::Regular,
            experience_points: 0.0,

            weapon_set: WeaponSet::new(),
            weapon_bonus_multiplier: 1.0,
            cur_weapon_set_flags: WeaponSetFlags::new(),
            armor_set_flags: ArmorSetFlagBits::default(),
            weapon_bonus_condition: WeaponBonusConditionFlags::empty(),
            last_weapon_condition: [0; WEAPONSLOT_COUNT],
            special_power_bits: SpecialPowerMask::default(),

            sole_healing_benefactor_id: INVALID_ID,
            sole_healing_benefactor_expiration_frame: 0,

            disabled_mask: DisabledMaskType::none(),
            disabled_till_frame: [NEVER; DISABLED_COUNT],
            smc_until: NEVER,
            special_model_condition_flag: ModelConditionFlags::empty(),
            invulnerable_until_frame: 0,

            trigger_info: Default::default(),
            entered_or_exited_frame: 0,
            num_trigger_areas_active: 0,

            layer: PathfindLayerEnum::Ground,
            destination_layer: PathfindLayerEnum::Ground,

            formation_id: FormationID::NONE,
            formation_offset: Coord2D::ZERO,

            command_set_string_override: AsciiString::new(),
            safe_occlusion_frame: 0,
            carrier_deck_height: 0.0,
            drawable: None,

            // Initialize visibility flags - by default all players see the object (will be updated by rendering)
            visibility_flags: [true; MAX_PLAYER_COUNT],
            visibility_alpha: [1.0; MAX_PLAYER_COUNT],
            last_visibility_update_frame: 0,

            is_selectable: thing_template.is_kind_of(KindOf::Selectable),
            modules_ready: false,
            single_use_command_used: false,
            is_receiving_difficulty_bonus: false,
            lifecycle: ObjectLifecycle::Alive,
            pathfinding_owner: None,
            uses_classified_pathfinding_footprint: false,
            ambient_lifecycle_admitted: false,

            #[cfg(any(debug_assertions, feature = "internal"))]
            has_died_already: false,
        }
    }

    /// onCreate then initObject with nothing between them, for Objects that
    /// do not join a partition in between. Births that do use `run_on_create`,
    /// partition registration, then `init_object_after_create`.
    pub fn init_object(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.run_on_create();
        self.init_object_after_create();
        Ok(())
    }

    /// C++ ThingFactory::newObject (ThingFactory.cpp:303-311): every
    /// CreateModule's onCreate, before partition registration.
    pub fn run_on_create(&mut self) {
        self.install_template_weapons();
        self.run_create_hooks(false);
        if self.firing_tracker.is_none() && self.weapon_set.has_any_weapons() {
            self.firing_tracker = Some(Box::new(FiringTracker::new(self.id)));
        }
    }

    /// C++ `Object::initObject` (Object.cpp:495), after partition registration.
    pub fn init_object_after_create(&mut self) {
        self.init_object_cpp_sequence(None);
    }

    pub(crate) fn init_core_restored_birth(
        &mut self,
        logic: &mut crate::system::game_logic::GameLogic,
    ) {
        self.init_object_cpp_sequence(Some(logic));
    }

    fn install_template_weapons(&mut self) {
        if self.weapon_set.has_weapon_template_sets() {
            return;
        }
        for engine_set in self.thing_template.weapon_template_sets() {
            let Ok(set) = crate::weapon::WeaponTemplateSet::from_engine_set(engine_set, |name| {
                crate::weapon::with_weapon_store(|store| {
                    store.find_weapon_template(name.as_str()).cloned()
                })
                .ok()
                .flatten()
            }) else {
                continue;
            };
            self.weapon_set.add_weapon_template_set(set);
        }
        if self.weapon_set.has_weapon_template_sets() {
            let _ = self.refresh_weapon_set();
        }
    }

    /// Notify create modules that construction has completed.
    pub fn on_build_complete(&mut self) {
        self.run_create_hooks(true);
    }

    /// C++ `CreateModule::getObject()` is this `Object`, already mutably borrowed.
    /// Hooks receive it directly so they do not re-lock or stash a raw pointer.
    fn run_create_hooks(&mut self, build_complete: bool) {
        let modules = self.modules_with_interface(ModuleInterfaceType::CREATE);
        let object_id = self.id;
        for module in modules {
            module.with_module(|module| {
                if let Some(create) = module.get_create_interface() {
                    if build_complete {
                        if create.should_do_on_build_complete() {
                            create.on_build_complete_with_owner(self);
                        }
                    } else {
                        create.on_create_with_owner(self);
                    }
                } else {
                    log::debug!(
                        "Object {} module '{}' advertises CREATE but has no create interface",
                        object_id,
                        module.get_module_name_key()
                    );
                }
            });
        }
    }

    /// C++ Object::onDestroy: notify modules immediately, retaining their
    /// state and the client association until processDestroyList deletes us.
    pub fn on_destroy(&mut self) {
        Self::on_destroy_with_owner(&mut DeleteOwner::Borrowed(self), None, None);
    }

    /// Preserve C++ synchronous onDelete order on the still-admitted parent.
    pub(crate) fn on_destroy_with_owner(
        owner: &mut DeleteOwner<'_>,
        radar: Option<(
            &crate::player::PlayerList,
            &mut dyn crate::player::RadarEdgeServices,
        )>,
        deletion: Option<&mut (dyn super::ObjectDeletionServices + '_)>,
    ) {
        let marked_destroyed = owner.with_mut(|object| {
            if object.lifecycle != ObjectLifecycle::Alive {
                return false;
            }
            object.lifecycle = ObjectLifecycle::DestroyNotified;
            object.status.set_status(ObjectStatusTypes::Destroyed);
            true
        });
        if marked_destroyed == Some(true) {
            Self::run_on_delete_callbacks(owner, radar, deletion);
        }
    }

    fn run_on_delete_callbacks(
        owner: &mut DeleteOwner<'_>,
        mut radar: Option<(
            &crate::player::PlayerList,
            &mut dyn crate::player::RadarEdgeServices,
        )>,
        mut deletion: Option<&mut (dyn super::ObjectDeletionServices + '_)>,
    ) {
        release_destroy_container(owner);
        let Some(modules) = owner.with_mut(|object| object.modules.clone()) else {
            return;
        };
        for entry in modules {
            if let Some((players, radar)) = radar.as_mut() {
                let disabled = owner
                    .with_mut(|object| object.is_disabled())
                    .unwrap_or(true);
                let prepared = entry.with_module(|module| {
                    radar_upgrade_mut(module)
                        .map(|upgrade| upgrade.enabled_applied_radar_proof(disabled))
                });
                if let Some(proof) = prepared {
                    if let Some(proof) = proof {
                        let controller = owner
                            .with_mut(|object| object.get_controlling_player_id())
                            .flatten();
                        if let Some(player) =
                            controller.and_then(|id| players.get_player(id as PlayerIndex))
                        {
                            player
                                .write()
                                .expect("deleted radar owner poisoned")
                                .remove_radar_owned(proof, &mut **radar);
                        }
                        // CPP commits executed=false even when there is no player.
                        entry.with_module(|module| {
                            if let Some(upgrade) = radar_upgrade_mut(module) {
                                upgrade.set_applied_owned(false);
                            }
                        });
                    }
                    // RadarUpgrade has no extra Module::onDelete body.
                    continue;
                }
            }
            entry.with_module(|module| {
                notify_deleted_module(module, owner, deletion.as_deref_mut())
            });
        }
        // Object.cpp:741 removes the object's look after onDelete callbacks.
        owner.with_mut(|object| {
            if let Some(deletion) = deletion {
                deletion.refresh_destroyed_partition(object);
            } else {
                object.handle_partition_cell_maintenance();
            }
        });
    }

    /// Bind this object's admitted world before lifecycle callbacks can run.
    pub(crate) fn bind_pathfinding_owner(
        &mut self,
        owner: &Arc<crate::system::engine_stores::EngineStores>,
    ) -> Result<(), String> {
        if let Some(existing) = self.pathfinding_owner.as_ref() {
            if !Arc::ptr_eq(existing, owner) {
                return Err("object already belongs to another pathfinding owner".into());
            }
            return Ok(());
        }
        self.pathfinding_owner = Some(Arc::clone(owner));
        Ok(())
    }

    pub(crate) fn bind_scaffold_pathfinding_owner(
        &mut self,
        owner: &Arc<crate::system::engine_stores::EngineStores>,
    ) -> Result<(), String> {
        self.bind_pathfinding_owner(owner)?;
        self.mark_classified_pathfinding_footprint();
        Ok(())
    }

    pub(crate) fn mark_classified_pathfinding_footprint(&mut self) {
        debug_assert!(self.pathfinding_owner.is_some());
        self.uses_classified_pathfinding_footprint = true;
    }

    pub(crate) fn classified_pathfinding_owner(
        &self,
    ) -> Option<&Arc<crate::system::engine_stores::EngineStores>> {
        self.pathfinding_owner
            .as_ref()
            .filter(|_| self.uses_classified_pathfinding_footprint)
    }

    /// Standalone deletion adapter; a GameLogic owner uses the bound world
    /// services below rather than discovering another world during cleanup.
    pub(crate) fn run_destructor_tail(&mut self) {
        self.finish_destroy_with_game_logic_services(|object_id, action| match action {
            ObjectDestroyServiceAction::UnregisterUpdateModule(update_module) => {
                let _ = crate::helpers::TheGameLogic::unregister_update_module(
                    object_id,
                    update_module,
                );
            }
            ObjectDestroyServiceAction::ReclassifyDetachedWall => {
                // Only the driving GameLogic can resolve remaining live walls.
            }
            ObjectDestroyServiceAction::MarkTriggerAreasChanged => {
                crate::helpers::TheGameLogic::mark_objects_changed_trigger_areas();
            }
            ObjectDestroyServiceAction::NotifyObjectCountChanged => {
                crate::helpers::TheScriptEngine::notify_of_object_creation_or_destruction();
            }
            ObjectDestroyServiceAction::SendObjectDestroyed => {
                if let Some(client) = crate::helpers::TheGameClient::get() {
                    client.clear_object_model_draws(object_id);
                }
            }
            ObjectDestroyServiceAction::DestroyObject(child) => {
                let _ = crate::helpers::TheGameLogic::destroy_object_by_id(child);
            }
        });
    }

    /// Finish logical deletion even if a query Arc keeps Rust storage alive.
    pub(crate) fn finish_destroy_with_game_logic_services(
        &mut self,
        mut service: impl FnMut(ObjectID, ObjectDestroyServiceAction),
    ) {
        if self.lifecycle == ObjectLifecycle::Finalized {
            return;
        }
        self.on_destroy();
        self.lifecycle = ObjectLifecycle::Finalized;
        for module in self.update_module_registrations.drain(..) {
            service(
                self.id,
                ObjectDestroyServiceAction::UnregisterUpdateModule(module.module),
            );
        }
        self.run_destructor_tail_with_game_logic_service(&mut service);
    }

    /// C++ Object::~Object: pathfinder, frame stamps, radar, client, team,
    /// group, module release, then named-script cleanup.
    fn run_destructor_tail_with_game_logic_service(
        &mut self,
        service: &mut impl FnMut(ObjectID, ObjectDestroyServiceAction),
    ) {
        // GameLogic.cpp:2498–2505 unlinks and removes this object's ID
        // before calling the destructor. AIPathfind.cpp:3728–3751 therefore
        // cannot resolve its shape for splats, but still rebuilds Wall cells.
        if self.pathfinding_owner.is_some()
            && self.is_kind_of(KindOf::WalkOnTopOfWall)
            && self.is_kind_of(KindOf::Immobile)
            && !self.is_kind_of(KindOf::Mine)
            && !self.is_kind_of(KindOf::Projectile)
            && !self.is_kind_of(KindOf::BridgeTower)
            && !self.is_kind_of(KindOf::BlastCrater)
            && !(self.get_template().get_fence_width() > 0.0
                && !self.is_kind_of(KindOf::DefensiveWall))
        {
            // Immobile walls have no unit position/goal removal phase.
            service(self.id, ObjectDestroyServiceAction::ReclassifyDetachedWall);
        }
        self.remove_destructor_footprint();

        if !self.is_kind_of(KindOf::Projectile) && !self.is_kind_of(KindOf::Inert) {
            service(self.id, ObjectDestroyServiceAction::MarkTriggerAreasChanged);
            service(
                self.id,
                ObjectDestroyServiceAction::NotifyObjectCountChanged,
            );
        }

        if self.radar_data.is_some() {
            let radar = game_engine::common::system::radar::get_radar_system();
            if let Ok(mut radar_guard) = radar.write() {
                radar_guard.remove_object(self.id);
            }
            self.radar_data = None;
        }

        service(self.id, ObjectDestroyServiceAction::SendObjectDestroyed);
        if let Some(drawable) = self.drawable.as_ref() {
            let world = self
                .owning_world_services()
                .or_else(crate::system::engine_stores::try_active_services);
            super::drawable::retire_object_drawable(drawable, world);
        }
        self.drawable = None;

        let _ = self.set_team(None);

        if let Some(group) = self.get_group() {
            if let Ok(mut group_guard) = group.write() {
                let _ = group_guard.remove(self.id);
            }
        }
        self.group_id = None;

        // C++ module destructors run here, after team/group cleanup and
        // before the module list is released.
        for entry in self.modules.clone() {
            let worker = entry.with_module(|module| {
                module
                    .as_any_mut()
                    .downcast_mut::<crate::object::behavior::rebuild_hole_behavior::RebuildHoleBehaviorModule>()
                    .and_then(|hole| hole.behavior_mut().take_worker_for_destructor())
            });
            if let Some(worker_id) = worker {
                service(self.id, ObjectDestroyServiceAction::DestroyObject(worker_id));
            }
        }

        // C++ deletes modules only after team/group cleanup. Release interface
        // proxies too: each refers to the same module, not an independent state.
        self.ai = None;
        self.physics = None;
        self.upgrade_module_handles.clear();
        self.behaviors.clear();
        self.modules.clear();
        self.body = None;
        self.modules_ready = false;

        let object_id = self.id;
        self.id = INVALID_ID;
        if let Some(world) = self.owning_world_services() {
            let scripts = world.scripts();
            if let Ok(mut engine) = scripts.engine().write() {
                if let Some(engine) = engine.as_mut() {
                    engine.notify_of_object_destruction_in(object_id, scripts.named_objects());
                }
            }
        } else if let Ok(mut engine) = crate::scripting::engine::get_script_engine().write() {
            if let Some(engine) = engine.as_mut() {
                engine.notify_of_object_destruction(object_id);
            }
        }

        crate::control_bar::mark_ui_dirty_for(self);
        // Once the pathfinding callback has run, a query Arc may retain this
        // finalized Object but no longer needs to keep the whole world alive.
        self.pathfinding_owner = None;
    }

    fn remove_destructor_footprint(&self) {
        if let Some(owner) = self.classified_pathfinding_owner() {
            // Object.cpp:584 removes the old cells by their owning ObjectID.
            if let Err(error) = owner.classify_owned_object_footprint(self, false) {
                log::error!("cannot remove owned footprint {}: {error}", self.id);
            }
            return;
        }

        let pos = *self.get_position();
        // Explicit Core owners stay pinned to this object. Unbound legacy
        // objects retain the old TheAI/TheTerrainLogic fallback until their
        // admission path is migrated as a complete pair.
        let (terrain_owner, ai_owner) = match self.pathfinding_owner.as_ref() {
            Some(owner) => (
                Arc::clone(owner.services().terrain()),
                Arc::clone(owner.ai()),
            ),
            None => {
                let Some(core) = crate::system::engine_stores::published_core_for_game_logic()
                else {
                    return;
                };
                (Arc::clone(core.services().terrain()), Arc::clone(core.ai()))
            }
        };
        if let Ok(terrain) = terrain_owner.read() {
            let footprint = crate::ai::object_footprint_positions_with_height(self, |x, y| {
                terrain.get_layer_height(
                    x,
                    y,
                    crate::path::PathfindLayerEnum::Ground,
                    None,
                    false,
                )
            })
            .unwrap_or_else(|| vec![pos]);
            if let Ok(ai) = ai_owner.read() {
                if let Some(pathfinder) = ai.pathfinder() {
                    if let Ok(mut pathfinder) = pathfinder.write() {
                        pathfinder.remove_object_from_map_at_positions(&footprint);
                        pathfinder.remove_wall_from_object(self);
                    }
                }
            }
        }
    }

    /// Internal destroy routine that performs per-object module cleanup
    /// without touching the global `GameLogic` instance directly.
    #[cfg(test)]
    pub(crate) fn on_destroy_internal(&mut self) {
        Self::run_on_delete_callbacks(&mut DeleteOwner::Borrowed(self), None, None);
    }

    // Core identification methods
    pub fn get_id(&self) -> ObjectID {
        self.id
    }

    pub fn get_object_id(&self) -> ObjectID {
        self.id
    }

    pub fn get_name(&self) -> &AsciiString {
        &self.name
    }

    pub fn set_name(&mut self, name: AsciiString) {
        self.name = name;
    }

    pub fn is_receiving_difficulty_bonus(&self) -> bool {
        self.is_receiving_difficulty_bonus
    }

    // Linked list navigation
    pub fn get_next_object_id(&self) -> Option<ObjectID> {
        self.next_object_id
    }

    pub fn get_prev_object_id(&self) -> Option<ObjectID> {
        self.prev_object_id
    }

    pub(crate) fn set_next_object_id(&mut self, next_object_id: Option<ObjectID>) {
        self.next_object_id = next_object_id.filter(|id| *id != INVALID_ID);
    }

    pub(crate) fn set_prev_object_id(&mut self, prev_object_id: Option<ObjectID>) {
        self.prev_object_id = prev_object_id.filter(|id| *id != INVALID_ID);
    }

    pub fn get_next_object(&self) -> Option<Arc<RwLock<Object>>> {
        // C++ Object::getNextObject (Object.h:155) returns m_next with no
        // dual-world gate. Registry lookup already falls back to GameLogic.
        self.next_object_id
            .and_then(|object_id| OBJECT_REGISTRY.get_object(object_id))
    }

    pub fn get_prev_object(&self) -> Option<Arc<RwLock<Object>>> {
        // C++ Object::getNextObject sibling: m_prev, no empty-world skip.
        self.prev_object_id
            .and_then(|object_id| OBJECT_REGISTRY.get_object(object_id))
    }

    // Producer/Builder relationships
    pub fn get_producer_id(&self) -> ObjectID {
        self.producer_id
    }

    pub fn set_producer(&mut self, obj: Option<&Object>) {
        self.producer_id = obj.map(|o| o.get_id()).unwrap_or(INVALID_ID);
    }

    pub fn set_producer_id(&mut self, producer_id: ObjectID) {
        self.producer_id = producer_id;
    }

    pub fn get_builder_id(&self) -> ObjectID {
        self.builder_id
    }

    pub fn set_builder(&mut self, obj: Option<&Object>) {
        self.builder_id = obj.map(|o| o.get_id()).unwrap_or(INVALID_ID);
    }

    pub fn set_builder_id(&mut self, builder_id: ObjectID) {
        self.builder_id = builder_id;
    }

    // Team management
    pub(crate) fn is_admitted_to_team(&self, team: &Arc<RwLock<Team>>) -> bool {
        self.team_pin.as_ref().is_some_and(|pin| Arc::ptr_eq(pin, team))
    }

    pub(crate) fn admitted_team(&self) -> Result<Option<Arc<RwLock<Team>>>, String> {
        match (&self.team_pin, self.team_id) {
            (Some(team), Some(id)) => {
                if team
                    .try_read()
                    .map_err(|_| "admitted team borrowed")?
                    .get_id()
                    != id
                {
                    return Err("admitted team identity mismatch".into());
                }
                Ok(Some(Arc::clone(team)))
            }
            (None, None) => Ok(None),
            _ => Err("object team has no admitted owner".into()),
        }
    }
    pub fn get_team(&self) -> Option<Arc<RwLock<Team>>> {
        // An admitted team is an identity, not a request to find another
        // session's team with the same serialized id.
        if let Some(team) = &self.team_pin {
            return Some(Arc::clone(team));
        }
        if let Some(id) = self.team_id {
            if let Ok(factory) = crate::team::get_team_factory().lock() {
                if let Some(team) = factory.instances().find_by_id(id) {
                    return Some(team);
                }
            }
        }
        self.team_pin.clone()
    }

    pub fn get_team_id(&self) -> Option<TeamID> {
        if self.team_id.is_some() {
            return self.team_id;
        }
        self.team_pin
            .as_ref()
            .and_then(|t| t.read().ok())
            .map(|g| g.get_id())
    }

    pub fn set_team(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // C++ parity (Object::setTeam): if team owner is inactive, force neutral default team.
        let resolved_team = if let Some(team_ref) = team {
            let owner_inactive = team_ref
                .read()
                .ok()
                .and_then(|team_guard| team_guard.get_controlling_player_id())
                .and_then(|player_id| {
                    crate::player::with_player(player_id as Int, |player| {
                        !player.is_player_active()
                    })
                })
                .unwrap_or(false);

            if owner_inactive {
                player_list()
                    .read()
                    .ok()
                    .and_then(|list| list.get_neutral_player())
                    .and_then(|neutral| neutral.read().ok().and_then(|p| p.get_default_team()))
            } else {
                Some(team_ref)
            }
        } else {
            None
        };

        self.set_or_restore_team(resolved_team.clone(), false)?;
        // set_or_restore_team stores the resolved team (factory id or pin), so
        // the follow-up get_team() re-resolve would only re-take the team
        // factory lock to return the same handle; read it directly.
        self.original_team_name = resolved_team
            .as_ref()
            .and_then(|team_ref| team_ref.read().ok().map(|g| g.get_name().clone()))
            .unwrap_or_else(AsciiString::new);
        Ok(())
    }

    pub fn set_temporary_team(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.set_or_restore_team(team, false)
    }

    pub fn restore_original_team(
        &mut self,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        use crate::team::get_team_factory;

        if (self.get_team_id().is_none() && self.team_pin.is_none())
            || self.original_team_name.is_empty()
        {
            return Ok(());
        }

        let original_name = self.original_team_name.to_string();
        let published_team_factory = get_team_factory();
        let restored_team = published_team_factory
            .lock()
            .ok()
            .and_then(|mut factory| factory.find_team(&original_name));

        let Some(restored_team) = restored_team else {
            log::warn!(
                "Object::restore_original_team failed to resolve original team '{}'",
                original_name
            );
            return Ok(());
        };

        let current_team_id = self.get_team_id();
        let restored_team_id = restored_team
            .read()
            .ok()
            .map(|team_guard| team_guard.get_id());
        if current_team_id.is_some() && current_team_id == restored_team_id {
            return Ok(());
        }

        self.set_team(Some(restored_team))?;

        Ok(())
    }

    /// Get relationship to another object (mirrors C++ Object::getRelationshipTo).
    pub fn get_relationship_to(
        &self,
        other: &Object,
    ) -> crate::object::contain::open_contain::ObjectRelationship {
        use crate::common::Relationship;
        use crate::object::contain::open_contain::ObjectRelationship;
        // C++ Object::getRelationship has no ObjectID shortcut: an object is
        // an ally of itself through its own team.
        let relationship = self.relationship_to(other);

        match relationship {
            Relationship::Enemies => ObjectRelationship::Enemy,
            Relationship::Allies => ObjectRelationship::Ally,
            _ => ObjectRelationship::Neutral,
        }
    }

    // Status management
    pub fn is_destroyed(&self) -> bool {
        self.test_status(ObjectStatusTypes::Destroyed)
    }

    pub fn is_alive(&self) -> bool {
        !self.is_effectively_dead()
    }

    /// Convenience method for getting ID (alias for get_id())
    /// Some C++ code uses .id() instead of .get_id()
    pub fn id(&self) -> ObjectID {
        self.get_id()
    }

    pub(super) fn set_or_restore_team(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
        restoring: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if restoring {
            if let Some(world) = self.owning_world_services() {
                let players = world
                    .players()
                    .read()
                    .map_err(|_| "restoring Object's roster is poisoned")?;
                return self.set_or_restore_team_with_radar_services(
                    team,
                    true,
                    Some(&players),
                    None,
                    None,
                );
            }
        }
        self.set_or_restore_team_with_radar_services(team, restoring, None, None, None)
    }

    pub fn set_team_with_player_list_and_radar(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
        players: &crate::player::PlayerList,
        radar: &mut dyn crate::player::RadarEdgeServices,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.set_team_with_player_list_and_services(team, players, radar, None)
    }

    pub fn set_team_with_player_list_and_services(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
        players: &crate::player::PlayerList,
        radar: &mut dyn crate::player::RadarEdgeServices,
        power: Option<&mut dyn crate::player::PowerBrownoutServices>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.set_team_with_player_list_and_owner_services(team, players, Some(radar), power)
    }

    /// One concrete domain loan supplies both energy/brownout and radar output.
    pub fn set_team_with_player_list_and_power(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
        players: &crate::player::PlayerList,
        power: &mut dyn crate::player::PowerBrownoutServices,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.set_team_with_player_list_and_owner_services(team, players, None, Some(power))
    }

    fn set_team_with_player_list_and_owner_services(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
        players: &crate::player::PlayerList,
        radar: Option<&mut dyn crate::player::RadarEdgeServices>,
        power: Option<&mut dyn crate::player::PowerBrownoutServices>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let (Some(services), Some(team)) = (power.as_deref(), team.as_ref()) {
            services.validate_team(team)?;
        }
        let resolved = if let Some(team) = team {
            let inactive = team
                .read()
                .ok()
                .and_then(|team| team.get_controlling_player_id())
                .and_then(|id| players.get_player(id as PlayerIndex))
                .is_some_and(|player| {
                    !player
                        .read()
                        .expect("capture player poisoned")
                        .is_player_active()
                });
            if inactive {
                players.get_neutral_player().and_then(|player| {
                    player
                        .read()
                        .ok()
                        .and_then(|player| player.get_default_team())
                })
            } else {
                Some(team)
            }
        } else {
            None
        };
        self.set_or_restore_team_with_radar_services(
            resolved.clone(),
            false,
            Some(players),
            radar,
            power,
        )?;
        self.original_team_name = resolved
            .as_ref()
            .and_then(|team| team.read().ok().map(|team| team.get_name().clone()))
            .unwrap_or_else(AsciiString::new);
        Ok(())
    }

    fn set_or_restore_team_with_radar_services(
        &mut self,
        team: Option<Arc<RwLock<Team>>>,
        restoring: bool,
        players: Option<&crate::player::PlayerList>,
        radar: Option<&mut dyn crate::player::RadarEdgeServices>,
        mut power: Option<&mut dyn crate::player::PowerBrownoutServices>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let old_team = self.get_team();
        let old_team_id = self.get_team_id();
        // CPP Object.cpp:830 compares pointer identity, not serialized IDs.
        let same_team = match (&old_team, &team) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if same_team {
            return Ok(());
        }

        let old_player_id = old_team
            .as_ref()
            .and_then(|team_ref| team_ref.read().ok())
            .and_then(|team_guard| team_guard.get_controlling_player_id());
        let incoming_player_id = team
            .as_ref()
            .and_then(|team_ref| team_ref.read().ok())
            .and_then(|team_guard| team_guard.get_controlling_player_id());
        let mut old_membership_changed = true;
        if let Some(power) = power.as_deref() {
            for controller in [old_player_id, incoming_player_id].into_iter().flatten() {
                power.validate_borrowed_membership(controller as PlayerIndex, self)?;
            }
            // CPP Object.cpp837 removes the member before the old-player callback.
            if let Some(old) = &old_team {
                let mut old = old.write().map_err(|_| "power departure team poisoned")?;
                old_membership_changed = old.get_members().contains(&self.id);
                if old_membership_changed {
                    old.remove_member(self.id);
                }
            }
        }
        // CPP Object.cpp:827-854 removes the old player's membership before
        // binding the new team. Player's borrowed-object callback is the one
        // energy admission path and already excludes UnderConstruction.
        if power
            .as_ref()
            .map_or(old_player_id != incoming_player_id, |_| {
                old_membership_changed
            })
        {
            let old_player = if let Some(players) = players {
                old_player_id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
            } else {
                player_list().read().ok().and_then(|players| {
                    old_player_id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
                })
            };
            if let Some(player) = old_player {
                let mut player = player.write().expect("capture old player poisoned");
                if self.modules_ready && player.get_num_battle_plans_active() > 0 {
                    player.remove_battle_plan_bonuses_for_object(self);
                }
                if let Some(services) = power.as_deref_mut() {
                    let index = player.get_player_index();
                    let brownout = player.change_owned_membership_power(self, false, services.frame());
                    drop(player);
                    if let Some(brownout) = brownout {
                        services.apply_brownout(index, brownout, self)?;
                    }
                    services.membership_idle_worker(index, self, false)?;
                } else {
                    player.remove_owned_object_for_object(self);
                }
            }
        }

        // Keep the exact admitted team. ID-only restored objects may resolve
        // through their restore boundary until they are explicitly rebound.
        self.team_id = team
            .as_ref()
            .and_then(|team| team.read().ok().map(|team| team.get_id()));
        self.team_pin = team;

        let new_team = self.get_team();
        let new_team_id = self.get_team_id();
        let mut new_membership_changed = true;
        if power.is_some() {
            if let Some(new) = &new_team {
                // CPP Object.cpp852 prepends before the arrival energy callback.
                let mut new = new.write().map_err(|_| "power arrival team poisoned")?;
                new_membership_changed = !new.get_members().contains(&self.id);
                if new_membership_changed {
                    new.add_member(self.id);
                }
            }
        }

        let new_player_id = new_team
            .as_ref()
            .and_then(|team_ref| team_ref.read().ok())
            .and_then(|team_guard| team_guard.get_controlling_player_id());

        if power
            .as_ref()
            .map_or(old_player_id != new_player_id, |_| new_membership_changed)
        {
            let new_player = if let Some(players) = players {
                new_player_id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
            } else {
                let __player_list_arc = player_list();
        let Ok(players) = __player_list_arc.read() else {
                    return Ok(());
                };
                new_player_id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
            };
            if let Some(player_handle) = new_player {
                let mut player = player_handle.write().expect("capture new player poisoned");
                if let Some(services) = power.as_deref_mut() {
                    let index = player.get_player_index();
                    let brownout = player.change_owned_membership_power(self, true, services.frame());
                    drop(player);
                    if let Some(brownout) = brownout {
                        services.apply_brownout(index, brownout, self)?;
                    }
                    services.membership_idle_worker(index, self, true)?;
                    player = player_handle
                        .write()
                        .map_err(|_| "power arrival player poisoned")?;
                } else {
                    player.add_owned_object_for_object(self);
                }
                if self.modules_ready && player.get_num_battle_plans_active() > 0 {
                    player.apply_battle_plan_bonuses_for_object(self);
                }
            }
            self.notify_team_switch_side_effects(
                old_player_id.map(|id| id as i32),
                new_player_id.map(|id| id as i32),
            );
        }

        // Keep per-team member lists in sync with object team ownership.
        // Use non-blocking team locks to avoid lock inversion with callers that already
        // hold team write locks while changing object ownership.
        if power.is_none() {
            if let Some(old_team_ref) = old_team {
                if let Ok(mut old_team_guard) = old_team_ref.try_write() {
                    old_team_guard.remove_member(self.id);
                }
            }
            if let Some(new_team_ref) = new_team {
                if let Ok(mut new_team_guard) = new_team_ref.try_write() {
                    new_team_guard.add_member(self.id);
                }
            }
        }

        self.finish_team_switch_with_services(
            old_team_id,
            new_team_id,
            old_player_id,
            new_player_id,
            restoring,
            players,
            radar,
            power,
        )
    }

    pub(super) fn finish_team_switch_with_services(
        &mut self,
        old_team_id: Option<crate::team::TeamID>,
        new_team_id: Option<crate::team::TeamID>,
        old_player_id: Option<u32>,
        new_player_id: Option<u32>,
        restoring: bool,
        players: Option<&crate::player::PlayerList>,
        radar: Option<&mut dyn crate::player::RadarEdgeServices>,
        mut power: Option<&mut dyn crate::player::PowerBrownoutServices>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // One player-list read covers both the capture hand-off and the
        // initial-capture-bonus lookup; owners are cloned out so no guard is
        // held while the callbacks run. `award_initial_capture_bonus_if_needed`
        // treats `None` as "no new owner", matching the previous skip.
        let lookup = |players: &crate::player::PlayerList, id: Option<UnsignedInt>| {
            id.and_then(|id| players.get_player(id as PlayerIndex).cloned())
        };
        let (old_owner, new_owner) = if let Some(players) = players {
            (
                lookup(players, old_player_id),
                lookup(players, new_player_id),
            )
        } else {
            match player_list().read() {
                Ok(players) => (
                    lookup(&players, old_player_id),
                    lookup(&players, new_player_id),
                ),
                Err(_) => (None, None),
            }
        };
        let capture_bonus_player = if restoring { None } else { new_owner.clone() };
        if old_team_id.is_some() && new_team_id.is_some() && !restoring {
            if let Some(radar) = radar {
                self.on_capture_with_radar_services(old_owner, new_owner, Some(radar));
            } else if let Some(power) = power.as_deref_mut() {
                self.on_capture_with_radar_services(
                    old_owner,
                    new_owner,
                    Some(power.radar_services()),
                );
            } else {
                self.on_capture_with_radar_services(old_owner, new_owner, None);
            }
        }

        if !restoring {
            self.award_initial_capture_bonus_if_needed(capture_bonus_player);
        }

        self.refresh_radar_object_from_state();

        // C++ parity: team switches update AI attitude from the new team prototype.
        self.apply_team_ai_profile();

        self.update_drawable_team_visuals();
        Ok(())
    }

    pub(super) fn apply_team_ai_profile(&self) {
        let team_name = {
            let team = self.get_team();
            team.and_then(|team_ref| team_ref.read().ok().map(|g| g.get_name().to_string()))
        };

        let attitude = team_name
            .as_deref()
            .and_then(|name| {
                crate::team::get_team_factory()
                    .lock()
                    .ok()
                    .and_then(|factory| factory.find_team_prototype(name))
            })
            .map(|prototype| match prototype.get_initial_team_attitude() {
                crate::team::AttitudeType::Sleep => AIAttitudeType::Sleep,
                crate::team::AttitudeType::Passive => AIAttitudeType::Passive,
                crate::team::AttitudeType::Alert => AIAttitudeType::Defensive,
                crate::team::AttitudeType::Aggressive => AIAttitudeType::Aggressive,
                crate::team::AttitudeType::Normal | crate::team::AttitudeType::Invalid => {
                    AIAttitudeType::Normal
                }
            });

        let Some(attitude) = attitude else {
            return;
        };

        if let Some(ai) = self.get_ai_update_interface() {
            if let Ok(mut ai_guard) = ai.lock() {
                let _ = ai_guard.set_attitude(attitude);
            }
        }
    }

    pub(super) fn set_id(&mut self, id: ObjectID) {
        self.id = id;
    }

    pub(crate) fn rekey_core_restored_birth(&mut self, id: ObjectID) -> Result<(), &'static str> {
        let provisional = self.id;
        if let Some(team) = self.get_team() {
            team.write()
                .map_err(|_| "birth team poisoned")?
                .rekey_restored_member(provisional, id);
        }
        if let Some(player) = self.get_controlling_player() {
            player
                .write()
                .map_err(|_| "birth controller poisoned")?
                .rekey_restored_owned_object(provisional, id);
        }
        if let Some(drawable) = self.drawable.as_ref() {
            drawable
                .write()
                .map_err(|_| "birth drawable poisoned")?
                .rekey_restored_object(id);
        }
        if let Some(tracker) = self.firing_tracker.as_mut() {
            tracker.rekey_restored_owner(id);
        }
        if let Some(tracker) = self.experience_tracker.as_mut() {
            tracker.rekey_restored_owner(id);
        }
        self.set_id(id);
        Ok(())
    }

    /// Handle object death - called when health reaches zero
    /// This is the entry point for death - it sets up the death state and then calls on_die()
    pub fn handle_death(&mut self, damage_info: Option<&DamageInfo>) {
        self.handle_death_with_destroy(damage_info, None);
    }

    pub(super) fn handle_death_with_destroy(
        &mut self,
        damage_info: Option<&DamageInfo>,
        destroy: Option<&mut dyn FnMut(&mut Object)>,
    ) {
        // Prevent multiple death calls
        if self.is_effectively_dead() {
            return;
        }

        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            if self.has_died_already {
                log::warn!("Object {} died multiple times!", self.id);
                return;
            }
        }

        // Mark as effectively dead immediately to prevent recursive death
        self.set_effectively_dead(true);

        // OBJECT_STATUS_DESTROYED is set later in GameLogic::destroyObject.

        log::debug!("Object {} is dying (health reached 0)", self.id);

        // Fire destruction event
        let killer_id = damage_info
            .map(|d| d.input.source_id)
            .filter(|&id| id != INVALID_ID);
        self.fire_destroyed_event(killer_id);

        // Call the main on_die method which handles all object-level death logic
        // If we have damage_info, call on_die; otherwise create a default one
        if let Some(damage) = damage_info {
            self.on_die_with_destroy(damage, destroy);
        } else {
            // Create a default damage info for death without damage
            let default_damage = DamageInfo {
                input: DamageInfoInput {
                    damage_type: DamageType::Unresistable,
                    death_type: DeathType::Normal,
                    amount: 0.0,
                    kill: true,
                    source_id: INVALID_ID,
                    ..Default::default()
                },
                ..Default::default()
            };
            self.on_die_with_destroy(&default_damage, destroy);
        }

        log::debug!("Object {} death processing complete", self.id);
    }

    /// Call OnDie hooks on all modules that support the die interface
    fn call_on_die_hooks(
        &mut self,
        damage_info: Option<&DamageInfo>,
        mut destroy: Option<&mut dyn FnMut(&mut Object)>,
    ) {
        let mut authored_contain = false;
        for entry in self.death_callback_entries() {
            let contain = entry.with_module(|module| {
                crate::contain_module_overrides::contain_handle_for_module(module)
            });
            if let Some(contain) = contain {
                authored_contain = true;
                if let Ok(mut contain) = contain.lock() {
                    if let Err(error) = contain.on_die_with_owner(self, damage_info) {
                        log::warn!("Object {} contain on_die failed: {}", self.id, error);
                    }
                }
                continue;
            }
            let destroys_actor = entry.with_module(|module| {
                let Some(damage) = damage_info else {
                    return false;
                };
                // MinefieldBehavior.cpp:500–503 calls destroyObject directly.
                // GameLogic may visit this same entry during onDelete.
                if minefield_behavior_module_mut(module).is_some() {
                    return true;
                }
                if let Some(wrapper) = die_module_wrapper_mut(module) {
                    if let Some(applies) = wrapper.destroy_die_applicable(self, damage) {
                        return applies;
                    }
                    // These die callbacks receive the current parent.
                    if wrapper.on_rebuild_hole_die_with_owner(self, damage)
                        || wrapper.on_create_object_die_with_owner(self, damage)
                    {
                        return false;
                    }
                    let _ = wrapper.on_die(damage);
                    return false;
                }
                if let Some(die_module) = ownerless_die_interface_mut(module) {
                    let _ = die_module.on_die(damage);
                }
                false
            });
            if destroys_actor {
                // GameLogic immediately runs onDestroy/onDelete after this entry loan.
                if let Some(destroy) = destroy.as_deref_mut() {
                    destroy(self);
                } else {
                    TheGameLogic::destroy_borrowed_object(self);
                }
            }
        }
        // Unauthored helper fixtures have no tag to visit. Factory-installed
        // containment always took its original authored position above.
        if !authored_contain {
            if let Some(contain) = self.contain.clone() {
                if let Ok(mut contain) = contain.lock() {
                    if let Err(error) = contain.on_die_with_owner(self, damage_info) {
                        log::warn!("Object {} contain on_die failed: {}", self.id, error);
                    }
                }
            }
        }
    }

    /// Check health and trigger death if needed
    /// Returns true if the object died
    ///
    /// C++ Reference: Object.cpp lines 1862-1892 (death check after attemptDamage)
    ///
    /// # Arguments
    /// * `damage_info` - Optional mutable reference to damage info (to set killed_target flag)
    ///
    /// # Returns
    /// * `true` - Object died and death was handled
    /// * `false` - Object is still alive
    ///
    /// # Behavior
    /// - Checks if health <= 0
    /// - Awards experience to attacker if this is a kill
    /// - Calls handle_death() to process death
    /// - Sets killed_target flag in damage_info if object died
    pub fn check_health_and_die(&mut self, damage_info: Option<&mut DamageInfo>) -> bool {
        if self.is_effectively_dead() {
            if let Some(info) = damage_info {
                info.output.killed_target = true;
            }
            return true;
        }

        let current_health = self.get_health();

        if current_health <= 0.0 {
            // Process death
            self.handle_death(damage_info.as_deref());

            // Mark that we killed the target
            if let Some(info) = damage_info {
                info.output.killed_target = true;
            }

            return true;
        }

        false
    }

    //=========================================================================
    // OBJECT DEATH AND CAPTURE HANDLING
    // C++ Reference: Object.cpp lines 4548-4647 (onDie), 4509-4544 (onCapture)
    //=========================================================================

    /// Central point for onDie logic - called when object dies
    /// C++ Reference: Object.cpp lines 4548-4647
    ///
    /// This method handles all object-level death processing:
    /// - Notifies all behavior modules via die interface
    /// - Handles spawner notification
    /// - Removes from radar
    /// - Clears terrain decals
    /// - Notifies team of death
    /// - Plays EVA notifications for locally controlled units
    /// - Handles rebuild hole logic for GLA structures
    ///
    /// # Arguments
    /// * `damage_info` - Information about the damage that caused death
    ///
    /// # Notes
    /// - This is called AFTER the object is marked as effectively dead
    /// - Multiple calls are prevented by has_died_already flag
    /// - This should only be called internally by handle_death()
    pub fn on_die(&mut self, damage_info: &DamageInfo) {
        self.on_die_with_destroy(damage_info, None);
    }

    fn on_die_with_destroy(
        &mut self,
        damage_info: &DamageInfo,
        destroy: Option<&mut dyn FnMut(&mut Object)>,
    ) {
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            if self.has_died_already {
                log::error!(
                    "Object::on_die has been called multiple times for object {}",
                    self.id
                );
                return;
            }
        }

        let self_inflicted = damage_info.input.source_id == self.id;
        self.on_die_detonate_booby_trap();
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            self.has_died_already = true;
        }

        // FIRST, call our die modules
        log::debug!("Object {} calling die modules", self.id);
        self.call_on_die_hooks(Some(damage_info), destroy);

        self.on_die_remove_from_radar();

        // Just in case I have been sporting one of those fancy Terrain Decals,
        // I naturally lose it now, because I'm dead.
        self.on_die_fade_terrain_decal();

        // Objects that were spawned from something need to tell their spawner that they have died
        if self.producer_id != INVALID_ID {
            let mut spawn_damage = damage_info.clone();
            let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(
                self.producer_id,
                |spawner| {
                    spawner.with_spawn_behavior_full_interface(|spawn_behavior| {
                        let _ = spawn_behavior.on_spawn_death(self.id, &mut spawn_damage);
                    });
                },
            );
        }

        // Handle partition cell maintenance
        self.handle_partition_cell_maintenance();

        // Notify team of object death. The script stays queued for the normal
        // flush so a busy script engine does not drop every pending team script.
        if let Some(world) = self.owning_world_services() {
            let team = self.team_pin.clone().or_else(|| {
                world.team_factory().lock().ok()?.instances().find_by_id(self.team_id?)
            });
            if let Some(team) = team
                && let Ok(team) = team.read()
            {
                team.notify_team_of_object_death(&world);
            }
        }

        // Play EVA notifications for locally controlled units
        if self.is_locally_controlled() && !self_inflicted {
            if self.is_kind_of(KindOf::Structure) && self.is_kind_of(KindOf::CountsForVictory) {
                log::debug!(
                    "Object {} (structure) lost - EVA notification would play",
                    self.id
                );
                if let Err(err) =
                    crate::helpers::TheEva::set_should_play_for(self, crate::helpers::EvaEvent::BuildingLost)
                {
                    log::warn!(
                        "Object {} failed to queue building lost EVA event: {:?}",
                        self.id,
                        err
                    );
                }
            } else if self.is_kind_of(KindOf::Infantry) || self.is_kind_of(KindOf::Vehicle) {
                log::debug!(
                    "Object {} (unit) lost - EVA notification would play",
                    self.id
                );
                if let Err(err) =
                    crate::helpers::TheEva::set_should_play_for(self, crate::helpers::EvaEvent::UnitLost)
                {
                    log::warn!(
                        "Object {} failed to queue unit lost EVA event: {:?}",
                        self.id,
                        err
                    );
                }
                self.on_die_unit_lost_fake_radar();
            }
        }

        if let Some(player) = self.get_controlling_player() {
            let _ = crate::player::with_player(player, |p| {
                crate::helpers::TheInGameUI::remove_idle_worker(self, p.get_player_index() as Int);
            });
        }

        self.on_die_rebuild_hole_transfer();

        log::debug!("Object {} on_die processing complete", self.id);
    }

    /// Kill the object instantly without going through normal damage sequence
    /// This is an overload of the kill() method that calls on_die() explicitly
    /// C++ Reference: Object.cpp lines 1930-1944
    ///
    /// # Arguments
    /// * `damage_type` - Optional damage type (defaults to Unresistable)
    /// * `death_type` - Optional death type (defaults to Normal)
    ///
    /// # Notes
    /// - This creates a DamageInfo with kill flag set
    /// - Calls attemptDamage() which will trigger on_die() internally
    /// - The existing kill_with_type() already handles this correctly
    pub fn kill_instant(
        &mut self,
        damage_type: Option<DamageType>,
        death_type: Option<DeathType>,
    ) -> Result<(), ObjectError> {
        // Delegate to existing implementation
        self.kill_with_type(damage_type, death_type)
    }

    /// Create an object for save/load when ThingFactory cannot rebuild the template yet.
    pub fn new_for_xfer_load(id: ObjectID, max_health: f32) -> Self {
        let template = Arc::new(DefaultThingTemplate::new("XferLoadObject".to_string()));
        let mut obj = Self::new_raw(template, id, ObjectStatusMaskType::none(), None);
        let mut module_data = crate::object::body::active_body::ActiveBodyModuleData::default();
        module_data.max_health = max_health;
        module_data.initial_health = max_health;
        // Element type is anchored by `obj.body = Some(body)` below.
        let body = Arc::new(Mutex::new(
            crate::object::body::active_body::ActiveBody::new_with_owner(module_data, obj.get_id()),
        ));
        obj.body = Some(body);
        obj.install_ctor_helpers(None);
        obj
    }

    /// Create a test object for unit tests
    #[cfg(any(test, feature = "internal"))]
    pub fn new_test(id: ObjectID, max_health: f32) -> Self {
        let template = Arc::new(DefaultThingTemplate::new("TestObject".to_string()));
        Self::new_test_from_template(id, max_health, template)
    }

    #[cfg(any(test, feature = "internal"))]
    pub fn new_test_from_template(
        id: ObjectID,
        max_health: f32,
        template: Arc<dyn ThingTemplate>,
    ) -> Self {
        let mut obj = Self::new_raw(template, id, ObjectStatusMaskType::none(), None);
        let mut module_data = crate::object::body::active_body::ActiveBodyModuleData::default();
        module_data.max_health = max_health;
        module_data.initial_health = max_health;
        // Element type is anchored by `obj.body = Some(body)` below.
        let body = Arc::new(Mutex::new(
            crate::object::body::active_body::ActiveBody::new_with_owner(module_data, obj.get_id()),
        ));
        obj.body = Some(body);
        obj.install_ctor_helpers(None);
        obj
    }

    /// Swap the thing template on a test object (KINDOF flags, trainable, etc.).
    #[cfg(any(test, feature = "internal"))]
    pub fn set_template_for_test(&mut self, template: Arc<dyn ThingTemplate>) {
        self.thing_template = template;
    }

    /// Attach a behavior module for unit tests / internal harnesses.
    #[cfg(any(test, feature = "internal"))]
    pub fn push_behavior_module_for_test(
        &mut self,
        behavior: Arc<Mutex<dyn crate::modules::BehaviorModuleInterface>>,
    ) {
        self.behaviors
            .push(BehaviorInterfaceHandle::injected(behavior));
    }

    /// Attach radar-object data so Object::attemptDamage can fire
    /// TheRadar->tryUnderAttackEvent (C++ Object.cpp:1852 m_radarData != NULL).
    #[cfg(any(test, feature = "internal"))]
    pub fn set_radar_data_for_test(&mut self, data: Option<Box<RadarObject>>) {
        self.radar_data = data;
    }

    /// C++ Object ctor always owns an ExperienceTracker. Test objects skip
    /// module install, so inherit-veterancy OCL tests attach one explicitly.
    #[cfg(any(test, feature = "internal"))]
    pub fn attach_experience_tracker_for_test(&mut self, trainable: bool) {
        let mut tracker = crate::experience::ExperienceTracker::new(self.id);
        tracker.set_trainable_override(trainable);
        self.experience_tracker = Some(Box::new(tracker));
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        if !self.modules_ready {
            return;
        }
        // The destructor tail reads the bound WorldServices; with none bound
        // there is no owner to retire into, so fail closed instead of panicking
        // inside Drop (a double panic aborts the whole process).
        if crate::system::engine_stores::try_active_services().is_none() {
            return;
        }
        if std::thread::panicking() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.run_destructor_tail();
            }));
        } else {
            self.run_destructor_tail();
        }
    }
}

#[cfg(test)]
mod team_membership_borrow_tests {
    use super::*;
    use crate::common::DefaultThingTemplate;
    use crate::object::registry::{test_isolation_lock, OBJECT_REGISTRY};
    use crate::player::{player_list, Player, PlayerTemplate};
    use std::sync::{Arc, Mutex, OnceLock, RwLock};

    struct RestorePlayers {
        players: Vec<Arc<RwLock<Player>>>,
        local_player_index: i32,
    }

    impl RestorePlayers {
        fn replace(players: &[Arc<RwLock<Player>>]) -> Self {
            let __player_list_arc = player_list();
        let mut list = __player_list_arc.write().unwrap();
            let previous = Self {
                players: list.iter().cloned().collect(),
                local_player_index: list.get_local_player_index(),
            };
            list.clear();
            for player in players {
                list.add_player(Arc::clone(player));
            }
            list.set_local_player_index(0);
            previous
        }
    }

    impl Drop for RestorePlayers {
        fn drop(&mut self) {
            let __player_list_arc = player_list();
                let mut list = __player_list_arc.write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            list.clear();
            for player in self.players.drain(..) {
                list.add_player(player);
            }
            list.set_local_player_index(self.local_player_index);
        }
    }

    fn make_playable_player(index: i32, name: &str) -> Arc<RwLock<Player>> {
        let player = Arc::new(RwLock::new(Player::new(index)));
        let mut template = PlayerTemplate::new(name.to_string());
        template.playable = true;
        player.write().unwrap().init(Arc::new(template));
        player
    }

    fn team_for_player(index: u32, player_index: u32) -> Arc<RwLock<Team>> {
        let team = Arc::new(RwLock::new(Team::new(
            format!("OwnershipTeam{index}").into(),
            index,
        )));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(player_index));
        team
    }

    #[test]
    fn registered_object_team_reassignment_keeps_owned_ids_and_power_balanced() {
        static TEST_STATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        let _state_guard = TEST_STATE_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _registry_guard = test_isolation_lock()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        OBJECT_REGISTRY.clear();

        let first = make_playable_player(0, "OwnershipFirst");
        let second = make_playable_player(1, "OwnershipSecond");
        let _restore_players = RestorePlayers::replace(&[Arc::clone(&first), Arc::clone(&second)]);
        let first_team = team_for_player(96_101, 0);
        let second_team = team_for_player(96_102, 1);

        let first_power_before = first.read().unwrap().get_energy().production();
        let second_power_before = second.read().unwrap().get_energy().production();
        let mut template = DefaultThingTemplate::new("PowerPlantMembershipTest".to_string());
        template.set_energy_production(10);
        template.add_kind_of(crate::common::KindOf::Structure);
        let object_id = 96_103;
        let object = Arc::new(RwLock::new(Object::new_test_from_template(
            object_id,
            100.0,
            Arc::new(template),
        )));
        OBJECT_REGISTRY.register_object(object_id, &object);

        object
            .write()
            .unwrap()
            .set_team(Some(Arc::clone(&first_team)))
            .expect("assign first playable team");
        assert_eq!(first.read().unwrap().get_all_objects(), vec![object_id]);
        assert!(second.read().unwrap().get_all_objects().is_empty());
        let first_power_after_add = first.read().unwrap().get_energy().production();
        let first_power_delta = first_power_after_add - first_power_before;
        assert!(
            first_power_delta > 0,
            "first owner should receive plant power"
        );

        object
            .write()
            .unwrap()
            .set_team(Some(Arc::clone(&second_team)))
            .expect("reassign second playable team");
        assert!(first.read().unwrap().get_all_objects().is_empty());
        assert_eq!(second.read().unwrap().get_all_objects(), vec![object_id]);
        let second_power_after_add = second.read().unwrap().get_energy().production();
        assert_eq!(
            second_power_after_add - second_power_before,
            first_power_delta,
            "reassignment must transfer the same production delta"
        );

        object
            .write()
            .unwrap()
            .set_team(None)
            .expect("remove final playable team");
        assert!(second.read().unwrap().get_all_objects().is_empty());
        assert_eq!(
            second.read().unwrap().get_energy().production(),
            second_power_before,
            "removing ownership must restore the prior power production"
        );

        OBJECT_REGISTRY.clear();
    }
}
