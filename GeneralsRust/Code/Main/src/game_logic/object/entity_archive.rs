// Keep the archived field names and order independent of runtime ownership.
generals_sim::flat_snapshot! {
    Object, "Object", {
        thing: Thing => thing,
        #[serde(default)]
        core: generals_sim::object::ObjectCore => core,
        id: ObjectId => id,
        team: Team => team,
        #[serde(skip)]
        spawn_behavior: Rare<generals_sim::object::spawn_behavior::SpawnBehaviorState> => life.spawn_behavior,
        #[serde(default)]
        owner_player_id: Option<u32> => owner_player_id,
        #[serde(default)]
        team_instance_name: String => identity.team_instance_name,
        #[serde(skip)]
        team_instance_id: Option<u32> => identity.team_instance_id,
        name: String => identity.name,
        status: ObjectStatus => status,
        #[serde(default)]
        death_effects: Rare<DeathEffects> => life.death_effects,
        #[serde(default)]
        model_condition_bits: u128 => model_condition_bits,
        #[serde(default)]
        rebuild_hole: Rare<generals_sim::rebuild_hole::RebuildHoleState> => life.rebuild_hole,
        producer_id: Option<ObjectId> => work.producer_id,
        #[serde(flatten)]
        construction: Construction => work.construction,
        #[serde(default)]
        dozer_tasks: Rare<dozer_tasks::DozerTasks> => work.dozer_tasks,
        #[serde(flatten)]
        supply: Supply => work.supply,
        #[serde(flatten)]
        docking: Docking => work.docking,
        #[serde(default)]
        railed_transit: Rare<generals_sim::railed_transport::RailedTransitState> => transit.railed_transit,
        #[serde(default)]
        railed_dock: Rare<generals_sim::railed_transport::RailedDockState> => transit.railed_dock,
        #[serde(default)]
        shock: generals_sim::shock::ShockPhysicsState => motion.shock,
        #[serde(default)]
        loose: Option<Box<generals_sim::body::loose::Loose>> => motion.loose,
        #[serde(default)]
        movement_yield: generals_sim::movement_yield::MovementYieldState => motion.movement_yield,
        #[serde(default)]
        physics_motion: generals_sim::physics_motion::PhysicsMotionState => motion.physics_motion,
        active_body_ledger: generals_sim::object::active_body::ActiveBodyLedger => active_body_ledger,
        movement: Movement => movement,
        experience: Experience => veterancy.experience,
        #[serde(default)]
        experience_sink: Option<ObjectId> => veterancy.experience_sink,
        #[serde(default = "default_experience_scalar")]
        experience_scalar: f32 => veterancy.experience_scalar,
        weapon: Option<Weapon> => armament.weapon,
        #[serde(default)]
        secondary_weapon: Option<Box<Weapon>> => armament.secondary_weapon,
        #[serde(default)]
        tertiary_weapon: Option<Box<Weapon>> => armament.tertiary_weapon,
        target: Option<ObjectId> => targeting.target,
        building_data: Option<Box<BuildingData>> => work.building_data,
        stored_resources: Resources => work.stored_resources,
        unit_ai_runtime: generals_sim::object::ai::UnitAiState => unit_ai_runtime,
        object_type: ObjectType => identity.object_type,
        template_name: String => identity.template_name,
        target_location: Option<Vec3> => targeting.target_location,
        force_attack: bool => targeting.force_attack,
        selection_radius: f32 => display.selection_radius,
        occupants: Vec<ObjectId> => transit.occupants,
        #[serde(default)]
        special_powers: Rare<SpecialPowerTimers> => abilities.special_powers,
        #[serde(default)]
        chinook_ai: Option<Box<generals_sim::chinook::ChinookAi>> => aircraft.chinook_ai,
        contained_by: Option<ObjectId> => transit.contained_by,
        #[serde(skip)]
        visual_object_generation: u64 => display.visual_object_generation,
        #[serde(skip)]
        visual_draw_identity_token: std::sync::Arc<()> => display.visual_draw_identity_token,
        #[serde(skip)]
        partition_namespace: runtime_attachment::RuntimeAttachment<()> => partition_namespace,
        #[serde(default = "default_pathfind_layer_ground")]
        pathfind_layer: u8 => motion.pathfind_layer,
        #[serde(skip)]
        native_die_runtime: crate::game_logic::native_die_definition::NativeDieRuntime => life.native_die_runtime,
        #[serde(skip)]
        native_lifecycle: Option<crate::game_logic::native_lifecycle::NativeLifecycleRuntime> => life.native_lifecycle,
        #[serde(default)]
        slow_death: Option<Box<generals_sim::object::slow_death::HostSlowDeathData>> => life.slow_death,
        #[serde(default)]
        payload: Rare<PayloadState> => effects.payload,
        #[serde(default)]
        area_effect: Rare<AreaEffectState> => effects.area_effect,
        #[serde(default)]
        jet_ai: Rare<HostJetAi> => aircraft.jet_ai,
        mine_data: Option<Box<crate::game_logic::host_mines::HostMineData>> => effects.mine_data,
        #[serde(default)]
        detector: Rare<generals_sim::stealth_detector::DetectorState> => sensors.detector,
        #[serde(default)]
        stealth_update: generals_sim::object::stealth_update::StealthUpdateRuntime => sensors.stealth_update,
        #[serde(default)]
        disguise: Rare<DisguiseState> => sensors.disguise,
        #[serde(default)]
        bonuses: bonuses::WeaponBonusState => armament.bonuses,
        #[serde(default)]
        turret_ai: turret_ai_state::TurretAiState => turrets.turret_ai,
        #[serde(skip)]
        turret_runtime: turret_runtime::HostTurretExtra => turrets.turret_runtime,
        #[serde(skip)]
        alt_turret_runtime: Option<Box<turret_runtime::HostTurretExtra>> => turrets.alt_turret_runtime,
        #[serde(skip)]
        alt_turret_ai: Option<Box<turret_ai_state::TurretAiState>> => turrets.alt_turret_ai,
        on_supply_run: bool => work.on_supply_run,
        #[serde(flatten)]
        surface: SurfaceContact => motion.surface,
        #[serde(flatten)]
        collision: CollisionResponse => motion.collision,
        #[serde(flatten)]
        blocking: BlockedMovement => motion.blocking,
        #[serde(flatten)]
        physics: BodyPhysics => motion.physics,
        #[serde(flatten)]
        locomotor: LocomotorState => motion.locomotor,
        #[serde(flatten)]
        navigation: RouteIntent => motion.navigation,
        #[serde(flatten)]
        upgrades: AppliedUpgrades => armament.upgrades,
        #[serde(flatten)]
        firing: WeaponControl => armament.firing,
        #[serde(flatten)]
        discharge: DischargeHistory => armament.discharge,
        #[serde(flatten)]
        powers: PowerActivation => abilities.powers,
        #[serde(flatten)]
        damage: DamageResponse => condition.damage,
        #[serde(flatten)]
        demise: DeathSequence => life.demise,
        #[serde(flatten)]
        healing: HealingSources => condition.healing,
        #[serde(flatten)]
        production: ProductionState => work.production,
        #[serde(flatten)]
        interactions: CaptureActions => abilities.interactions,
        #[serde(flatten)]
        passengers: PassengerHandling => transit.passengers,
        #[serde(default)]
        rider_change: Rare<generals_sim::rider_change::RiderChangeState> => rider_change,
        #[serde(flatten)]
        orders: OrderPolicy => orders,
        #[serde(flatten)]
        collapse: StructuralMotion => display.collapse,
        #[serde(flatten)]
        flights: FlightMission => aircraft.flights,
        #[serde(flatten)]
        squad: GroupMembership => squad,
        #[serde(flatten)]
        concealment: StealthAccess => sensors.concealment,
        #[serde(flatten)]
        vision: SightProjection => sensors.vision,
        #[serde(flatten)]
        sounds: SoundPlayback => display.sounds,
        #[serde(flatten)]
        appearance: DrawableAppearance => display.appearance,
        #[serde(flatten)]
        visuals: DrawPublication => display.visuals,
    }
    |saved| Self {
        thing: saved.thing,
        core: saved.core,
        id: saved.id,
        team: saved.team,
        life: ActorLifecycle {
            spawn_behavior: saved.spawn_behavior,
            death_effects: saved.death_effects,
            rebuild_hole: saved.rebuild_hole,
            native_die_runtime: saved.native_die_runtime,
            native_lifecycle: saved.native_lifecycle,
            slow_death: saved.slow_death,
            demise: saved.demise,
        },
        owner_player_id: saved.owner_player_id,
        identity: ActorIdentity {
            team_instance_name: saved.team_instance_name,
            team_instance_id: saved.team_instance_id,
            name: saved.name,
            object_type: saved.object_type,
            template_name: saved.template_name,
        },
        status: saved.status,
        model_condition_bits: saved.model_condition_bits,
        work: ActorWork {
            producer_id: saved.producer_id,
            construction: saved.construction,
            dozer_tasks: saved.dozer_tasks,
            supply: saved.supply,
            docking: saved.docking,
            building_data: saved.building_data,
            stored_resources: saved.stored_resources,
            on_supply_run: saved.on_supply_run,
            production: saved.production,
        },
        transit: ActorTransport {
            railed_transit: saved.railed_transit,
            railed_dock: saved.railed_dock,
            occupants: saved.occupants,
            contained_by: saved.contained_by,
            passengers: saved.passengers,
        },
        motion: ActorMotion {
            shock: saved.shock,
            loose: saved.loose,
            movement_yield: saved.movement_yield,
            physics_motion: saved.physics_motion,
            pathfind_layer: saved.pathfind_layer,
            surface: saved.surface,
            collision: saved.collision,
            blocking: saved.blocking,
            physics: saved.physics,
            locomotor: saved.locomotor,
            navigation: saved.navigation,
        },
        active_body_ledger: saved.active_body_ledger,
        movement: saved.movement,
        veterancy: ActorVeterancy {
            experience: saved.experience,
            experience_sink: saved.experience_sink,
            experience_scalar: saved.experience_scalar,
        },
        armament: ActorArmament {
            weapon: saved.weapon,
            secondary_weapon: saved.secondary_weapon,
            tertiary_weapon: saved.tertiary_weapon,
            bonuses: saved.bonuses,
            upgrades: saved.upgrades,
            firing: saved.firing,
            discharge: saved.discharge,
        },
        targeting: TargetOrders {
            target: saved.target,
            target_location: saved.target_location,
            force_attack: saved.force_attack,
        },
        unit_ai_runtime: saved.unit_ai_runtime,
        display: ActorDisplay {
            selection_radius: saved.selection_radius,
            visual_object_generation: saved.visual_object_generation,
            visual_draw_identity_token: saved.visual_draw_identity_token,
            collapse: saved.collapse,
            sounds: saved.sounds,
            appearance: saved.appearance,
            visuals: saved.visuals,
        },
        abilities: ActorAbilities {
            special_powers: saved.special_powers,
            powers: saved.powers,
            interactions: saved.interactions,
        },
        aircraft: ActorAircraft {
            chinook_ai: saved.chinook_ai,
            jet_ai: saved.jet_ai,
            flights: saved.flights,
        },
        partition_namespace: saved.partition_namespace,
        effects: ActorEffects {
            payload: saved.payload,
            area_effect: saved.area_effect,
            mine_data: saved.mine_data,
        },
        sensors: ActorSensors {
            detector: saved.detector,
            stealth_update: saved.stealth_update,
            disguise: saved.disguise,
            concealment: saved.concealment,
            vision: saved.vision,
        },
        turrets: ActorTurrets {
            turret_ai: saved.turret_ai,
            turret_runtime: saved.turret_runtime,
            alt_turret_runtime: saved.alt_turret_runtime,
            alt_turret_ai: saved.alt_turret_ai,
        },
        condition: ActorCondition {
            damage: saved.damage,
            healing: saved.healing,
        },
        rider_change: saved.rider_change,
        orders: saved.orders,
        squad: saved.squad,
    }
}
