use super::*;

impl Object {
    pub fn new(template: impl Into<SharedTemplate>, id: ObjectId, team: Team) -> Self {
        Self::new_with_logic_frame(template, id, team, 0)
    }

    /// Validate authored construction data before creating any object state.
    pub fn try_new(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
    ) -> generals_sim::GameLogicResult<Self> {
        Self::try_new_with_logic_frame(template, id, team, 0)
    }

    /// Construct an Object with the authoritative logic frame used by C++
    /// `Weapon::Weapon` when it schedules each temporary weapon's
    /// `SuspendFXFrame`.  The legacy constructor remains frame-zero for
    /// command/test callers that do not own a GameLogic clock.
    pub fn new_with_logic_frame(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
        logic_frame: u32,
    ) -> Self {
        Self::try_new_with_logic_frame(template, id, team, logic_frame)
            .expect("Object construction requires a valid authored turret definition")
    }

    /// Checked variant for callers admitting authored or otherwise untrusted content.
    pub fn try_new_with_logic_frame(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
        logic_frame: u32,
    ) -> generals_sim::GameLogicResult<Self> {
        let template = template.into();
        if let Some(source) = &template.receiving_client_template {
            source.validate_turret_slots().map_err(|error| {
                generals_sim::GameLogicError::Configuration(format!(
                    "Object '{}' turret definition: {error}",
                    template.name
                ))
            })?;
        }
        Ok(Self::new_with_initial_status(
            template,
            id,
            team,
            logic_frame,
            ObjectStatus::default(),
        ))
    }

    /// C++ Object receives its initial status from ThingFactory. This keeps
    /// constructor-owned state available before any world onCreate callback;
    /// supplying UNDER_CONSTRUCTION does not imply a dozer's one-HP scaffold.
    pub(crate) fn new_with_initial_status(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
        logic_frame: u32,
        initial_status: ObjectStatus,
    ) -> Self {
        let template = template.into();
        let runtime =
            crate::game_logic::host_temporary_weapon_behavior::standalone_temporary_weapon_runtime(
                &template,
                logic_frame,
            );
        Self::new_with_initial_status_and_temporary_weapons(
            template,
            id,
            team,
            logic_frame,
            initial_status,
            runtime,
            crate::game_logic::body_damage_rules::BodyDamagePolicy::StandaloneRetail,
        )
    }

    /// The receiving session supplies the already constructed private Weapons;
    /// this constructor never rebinds them or rediscovers their definition owner.
    pub(crate) fn new_with_initial_status_and_temporary_weapons(
        template: impl Into<SharedTemplate>,
        id: ObjectId,
        team: Team,
        logic_frame: u32,
        mut initial_status: ObjectStatus,
        temporary_weapon_runtime: generals_sim::weapon::temporary::TemporaryWeaponRuntimeBundle,
        body_damage_policy: crate::game_logic::body_damage_rules::BodyDamagePolicy,
    ) -> Self {
        let mut template = template.into();
        if template.selected_weapon_sets.is_none() {
            let base = [
                template.resolve_primary_weapon(logic_frame),
                template.resolve_secondary_weapon(logic_frame),
                template.resolve_tertiary_weapon(logic_frame),
            ];
            template.bind_selected_weapon_sets(base);
        }
        let initial_drawable_scale =
            crate::assets::mesh_asset_resolve::mesh_scale_from_template(&template);
        let template_name = template.name.clone();
        let authors_horde_update = template.horde_update.is_some();
        let inactive_body =
            template.body_kind == Some(crate::game_logic::thing::BodyKind::Inactive);
        let max_health = if inactive_body {
            0.0
        } else {
            template.max_health
        };
        // C++ ActiveBody ctor: current/prev/initial = INI InitialHealth; max = MaxHealth.
        let initial_health = if inactive_body {
            0.0
        } else {
            template.body_initial_health.unwrap_or(max_health)
        };
        initial_status.effectively_dead |= inactive_body;
        let (auto_acquire_idle_bits, forbid_player_commands) = template
            .receiving_client_template
            .as_ref()
            .and_then(|definition| definition.receiving_ai_policy())
            .unwrap_or((
                template.auto_acquire_enemies_when_idle,
                template.forbid_player_commands,
            ));
        let auto_acquire_when_idle = (auto_acquire_idle_bits
            & game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE)
            != 0;
        let mood_attack_check_rate = template
            .receiving_client_template
            .as_ref()
            .and_then(|definition| {
                definition
                    .receiving_ai_base_data()
                    .map(|data| data.mood_attack_check_rate())
            })
            .unwrap_or(template.mood_attack_check_rate);

        let cur_locomotor_name = template.locomotor_name.clone();
        let has_squish_collide =
            crate::game_logic::host_squish_collide::template_has_squish_collide(&template_name);
        // A normal player Enter requires a real Contain module.  Capture its
        // authored capacity before the template moves into `Thing`; do not
        // synthesize slots from the vehicle's footprint or selection radius.
        // Keep the older railed field as a snapshot compatibility bridge.
        let authored_transport_slots = if template.contain_module.kind.is_mobile_container()
            || template.contain_module.kind == crate::game_logic::ContainModuleKind::InternetHack
        {
            template.contain_module.slots
        } else {
            None
        }
        .or(template.railed_transport_slots)
        .unwrap_or(0);
        let authored_helix_contain = template.contain_module.is_helix_contain;
        let authored_passengers_allowed_to_fire =
            template.contain_module.passengers_allowed_to_fire;

        let object_type = spawn_type(&template);
        // C++ Object copies ThingTemplate::m_geometryInfo; pick radius is the
        // bounding circle (`Geometry.cpp:468-495`), not a KindOf table.
        let selection_radius = template.geometry_info.bounding_circle_radius();

        let building_data =
            (object_type == ObjectType::Building).then(|| spawn_building(&template));

        let special_power_cooldown = template.special_power_cooldown;
        let spawn_behavior = initial_spawn_behavior(&template);
        let subdual_damage_cap = template.subdual_damage_cap.max(0.0);
        let subdual_heal_rate_frames = template.subdual_heal_rate_frames;
        let subdual_heal_amount = template.subdual_heal_amount.max(0.0);
        let physics = BodyPhysics::from_template(&template);
        let shock_resistance = template.shock_resistance.max(0.0);
        // C++ PhysicsBehaviorModuleData: authored positive-nonzero shock rotation scales.
        let shock_max_yaw = template.shock_max_yaw;
        let shock_max_pitch = template.shock_max_pitch;
        let shock_max_roll = template.shock_max_roll;
        let collision = CollisionResponse::from_template(&template, has_squish_collide);
        let allow_bouncing = template.allow_bouncing;

        let (power_provided, power_consumed) = spawn_power(&template, building_data.as_ref());
        template.bind_weapon_set_create_policy();
        let tracker = template.weapon_tracker_bind();
        let dock_starting_boxes = template.dock_starting_boxes.unwrap_or(0);
        let vision_range = template.sight_range.max(0.0);
        let shroud_clearing_range = template.resolved_shroud_clearing_range().max(0.0);
        let locomotor_set_names = template.locomotor_set_names.clone();
        let turret = turret_spawn_for_thing_template(&template);
        let alt_turret = super::super::turret_spawn::turret_spawn_alt_for_thing_template(&template);
        let is_fs_fake = template.is_kind_of(crate::game_logic::KindOf::FSFake);

        let occlusion_delay_frames = template_occlusion_delay_frames(&template);
        let mut dozer_tasks = Rare::<dozer_tasks::DozerTasks>::default();
        if template
            .receiving_client_template
            .as_ref()
            .and_then(|source| source.dozer_ai_identity())
            .is_some()
        {
            dozer_tasks.finish_primary_reset(logic_frame);
        }
        let worker_ai_update = template
            .receiving_client_template
            .as_ref()
            .and_then(|definition| definition.dozer_ai_is_worker())
            .unwrap_or(false);
        let bone_fx_damage =
            crate::game_logic::host_bone_fx_damage::HostBoneFxDamageData::from_object_template(
                &template,
            )
            .map(Box::new);
        Self {
            core: generals_sim::object::ObjectCore::new(template.is_kind_of(KindOf::Selectable)),
            thing: Thing::new(template),
            id,
            team,
            owner_player_id: None,
            team_instance_name: String::new(),
            team_instance_id: None,
            name: String::new(),
            loose: None,
            status: initial_status,
            death_effects: Default::default(),
            model_condition_bits: 0,
            vision: SightProjection::new(vision_range, shroud_clearing_range),
            production: ProductionState::new(power_provided, power_consumed),
            rebuild_hole: Default::default(),
            producer_id: None,
            construction: Construction::default(),
            dozer_tasks,
            supply: Supply::new(dock_starting_boxes),
            docking: Docking::default(),
            railed_transit: Default::default(),
            railed_dock: Default::default(),
            healing: Default::default(),
            shock: generals_sim::shock::ShockPhysicsState::from_module_data(
                shock_resistance,
                shock_max_yaw,
                shock_max_pitch,
                shock_max_roll,
                allow_bouncing,
            ),
            surface: Default::default(),
            physics,
            damage: DamageResponse::new(body_damage_policy, bone_fx_damage),
            collision,
            collapse: Default::default(),
            interactions: Default::default(),
            powers: PowerActivation::new(special_power_cooldown, temporary_weapon_runtime),
            demise: Default::default(),
            native_die_runtime: Default::default(),
            native_lifecycle: None,
            slow_death: None,
            flights: Default::default(),
            payload: Default::default(),
            area_effect: Default::default(),
            squad: Default::default(),
            jet_ai: Default::default(),
            blocking: Default::default(),
            navigation: Default::default(),
            movement_yield: Default::default(),
            physics_motion: generals_sim::physics_motion::PhysicsMotionState {
                original_allow_bounce: allow_bouncing,
                ..Default::default()
            },
            locomotor: LocomotorState::new(locomotor_set_names, cur_locomotor_name),
            orders: OrderPolicy::new(
                worker_ai_update,
                mood_attack_check_rate,
                auto_acquire_idle_bits,
                forbid_player_commands,
            ),
            sounds: Default::default(),
            active_body_ledger: generals_sim::object::active_body::ActiveBodyLedger::new(
                initial_health,
                max_health,
                if inactive_body {
                    generals_sim::object::BodyDamageType::Pristine
                } else {
                    body_damage_policy.classify(initial_health, max_health)
                },
                subdual_damage_cap,
                subdual_heal_rate_frames,
                subdual_heal_amount,
            ),
            movement: Movement::default(),
            experience: Experience::default(),
            experience_sink: None,
            experience_scalar: 1.0,
            weapon: None,
            secondary_weapon: None,
            tertiary_weapon: None,
            target: None,
            building_data: building_data.map(Box::new),
            stored_resources: Resources::default(),
            unit_ai_runtime: generals_sim::object::ai::UnitAiState::with_auto_acquire(
                auto_acquire_when_idle,
            ),
            object_type,
            template_name,
            target_location: None,
            force_attack: false,
            selection_radius,
            appearance: DrawableAppearance::new(
                team,
                is_fs_fake,
                authors_horde_update,
                initial_drawable_scale,
                logic_frame.saturating_add(occlusion_delay_frames),
            ),
            occupants: Vec::new(),
            rider_change: Default::default(),
            passengers: PassengerHandling::new(
                authored_transport_slots,
                authored_passengers_allowed_to_fire,
                authored_helix_contain,
            ),
            special_powers: Default::default(),
            chinook_ai: None,
            contained_by: None,
            firing: Default::default(),
            visual_object_generation: 0,
            visual_draw_identity_token: std::sync::Arc::new(()),
            visuals: Default::default(),
            spawn_behavior,
            partition_namespace: Default::default(),
            pathfind_layer: 1,
            upgrades: Default::default(),
            mine_data: None,
            detector: Default::default(),
            stealth_update: Default::default(),
            disguise: Default::default(),
            concealment: Default::default(),
            bonuses: Default::default(),
            discharge: DischargeHistory::new(tracker),
            turret_ai: super::super::turret_ai_state::TurretAiState {
                turret_angle_deg: turret.angle_deg,
                turret_pitch_deg: turret.pitch_deg,
                turret_idle_scan_next_frame: 0,
                turret_idle_scanning: false,
                turret_idle_scan_desired_angle_deg: 0.0,
                turret_idle_scan_index: 0,
                turret_holding: false,
                turret_hold_until_frame: 0,
                turret_idle_recentering: false,
                turret_mood_target: false,
                turret_target_id: None,
                turret_force_attacking: false,
                turret_enabled: turret.enabled,
                turret_turn_rate_rad: turret.turn_rate_rad,
                turret_substate: TurretSubState::Idle,
                turret_rotating: false,
                turret_natural_angle_deg: turret.natural_angle_deg,
                turret_natural_pitch_deg: turret.natural_pitch_deg,
                turret_recenter_frames: turret.recenter_frames,
            },
            turret_runtime: super::super::turret_runtime::HostTurretExtra::from_spawn(&turret),
            alt_turret_runtime: alt_turret
                .as_ref()
                .map(super::super::turret_runtime::HostTurretExtra::from_spawn)
                .map(Box::new),
            alt_turret_ai: alt_turret
                .as_ref()
                .map(super::super::turret_ai_state::TurretAiState::from_spawn)
                .map(Box::new),
            on_supply_run: false,
        }
    }
}

fn spawn_type(template: &ThingTemplate) -> ObjectType {
    if template.is_kind_of(KindOf::Infantry) {
        ObjectType::Infantry
    } else if template.is_kind_of(KindOf::Vehicle) {
        ObjectType::Vehicle
    } else if template.is_kind_of(KindOf::Aircraft) {
        ObjectType::Aircraft
    } else if template.is_kind_of(KindOf::Structure) {
        ObjectType::Building
    } else {
        ObjectType::Neutral
    }
}

fn spawn_building(template: &ThingTemplate) -> BuildingData {
    let mut building = BuildingData::new(BuildingType::from_template_name(&template.name));
    // HealContain shares the occupied body count with GarrisonContain.
    // It must not turn a hospital into a garrison.
    use crate::game_logic::ContainModuleKind;
    let slots = match template.contain_module.kind {
        ContainModuleKind::Garrison | ContainModuleKind::Heal => template.contain_module.slots,
        _ => None,
    };
    if let Some(capacity) = slots.or(template.garrison_contain_max) {
        building.max_garrison = capacity;
    }
    building
}

fn spawn_power(template: &ThingTemplate, building: Option<&BuildingData>) -> (i32, i32) {
    use crate::game_logic::host_superweapon_kindof::{
        apply_energy_production_to_power, superweapon_energy_production_for_template,
    };
    // An authored EnergyProduction (including zero) takes precedence over
    // the retail superweapon fallback and the building category defaults.
    template
        .energy_production
        .or_else(|| superweapon_energy_production_for_template(&template.name))
        .map(apply_energy_production_to_power)
        .unwrap_or_else(|| building.map_or((0, 0), |b| (b.power_output, b.power_requirement)))
}
