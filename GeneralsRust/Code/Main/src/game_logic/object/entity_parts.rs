#[derive(Debug, Clone)]
pub struct ActorLifecycle {
    /// Saved through the SpawnBehavior roster continuation.
    pub(crate) spawn_behavior: Rare<generals_sim::object::spawn_behavior::SpawnBehaviorState>,
    /// Things an object does once, when it dies.
    pub death_effects: Rare<DeathEffects>,
    /// C++ RebuildHoleBehavior per-object runtime (module presence,
    /// `m_rebuildTemplate`, worker-wait clock deadline, `m_spawnerObjectID`,
    /// `m_workerID`, `m_reconstructingID`).
    pub rebuild_hole: Rare<generals_sim::rebuild_hole::RebuildHoleState>,
    /// Receiving authored module continuation, serialized in the versioned roster.
    pub(crate) native_die_runtime: crate::game_logic::native_die_definition::NativeDieRuntime,
    pub(crate) native_lifecycle:
        Option<crate::game_logic::native_lifecycle::NativeLifecycleRuntime>,
    /// C++ SlowDeathBehavior residual; the serde state itself is sim-owned.
    pub slow_death: Option<Box<generals_sim::object::slow_death::HostSlowDeathData>>,
    pub demise: DeathSequence,
}

#[derive(Debug, Clone)]
pub struct ActorIdentity {
    /// C++ Team instance name (`Team::getName`) for script team overrides.
    pub team_instance_name: String,
    /// Session-owned runtime identity; restored from the validated team roster.
    /// Names select authored definitions but do not identify sibling instances.
    pub(crate) team_instance_id: Option<u32>,
    /// Object name
    pub name: String,
    // Command system compatibility fields
    /// Object type identifier
    pub object_type: ObjectType,
    /// Template name for identification
    pub template_name: String,
}

#[derive(Debug, Clone)]
pub struct ActorWork {
    /// C++ Object::m_producerID (hole is producer of reconstructing building).
    pub producer_id: Option<ObjectId>,
    pub construction: Construction,
    /// Canonical requested/entered Dozer task owner, initialized with Object.
    pub dozer_tasks: Rare<dozer_tasks::DozerTasks>,
    pub supply: Supply,
    pub docking: Docking,
    /// Building-specific data (present for structures)
    pub building_data: Option<Box<BuildingData>>,
    /// Resource storage for buildings
    pub stored_resources: Resources,
    /// Between a supply pile and home, see [`Object::works_beside`]. Never saved.
    pub(crate) on_supply_run: bool,
    pub production: ProductionState,
}

#[derive(Debug, Clone)]
pub struct ActorTransport {
    /// C++ `RailedTransportAIUpdate` runtime (`m_inTransit`,
    /// `m_waypointDataLoaded`, `m_currentPath`, `m_path[0..m_numPaths]`).
    pub railed_transit: Rare<generals_sim::railed_transport::RailedTransitState>,
    /// Mutable RailedTransportDockUpdate state belongs to this object.
    pub(crate) railed_dock: Rare<generals_sim::railed_transport::RailedDockState>,
    /// Tracked occupants for transports/garrisons
    pub occupants: Vec<ObjectId>,
    /// C++ parity (Object::m_containedBy): when this unit is inside a
    /// transport/garrison, stores the container's ID.  None when free.
    pub contained_by: Option<ObjectId>,
    pub passengers: PassengerHandling,
}

#[derive(Debug, Clone)]
pub struct ActorMotion {
    /// C++ PhysicsBehavior shock rotation, stun, contact, and authored shock
    /// tuning continuation.
    pub shock: generals_sim::shock::ShockPhysicsState,
    /// Present once the shared rigid physics owns this body: a wreck, a hull
    /// in its last seconds, or a piece of either.
    pub loose: Option<Box<generals_sim::body::loose::Loose>>,
    /// C++ movement yield-negotiation (m_moveOutOfWay1/2 and friends).
    pub movement_yield: generals_sim::movement_yield::MovementYieldState,
    /// C++ PhysicsBehavior runtime friction modifiers and airborne/contact flags.
    /// Authored friction and mass live in [`BodyPhysics`].
    pub physics_motion: generals_sim::physics_motion::PhysicsMotionState,
    /// C++ `Object::m_layer` — bridge/deck vs ground. Copied onto riders at exit.
    pub pathfind_layer: u8,
    pub surface: SurfaceContact,
    pub collision: CollisionResponse,
    pub blocking: BlockedMovement,
    pub physics: BodyPhysics,
    pub locomotor: LocomotorState,
    pub navigation: RouteIntent,
}

#[derive(Debug, Clone)]
pub struct ActorVeterancy {
    /// Experience system
    pub experience: Experience,
    /// C++ ExperienceTracker::m_experienceSink — forward kill XP to this object.
    pub experience_sink: Option<ObjectId>,
    /// C++ ExperienceTracker::m_experienceScalar (ctor 1.0).
    pub experience_scalar: f32,
}

#[derive(Debug, Clone)]
pub struct ActorArmament {
    /// Primary weapon
    pub weapon: Option<Weapon>,
    /// Secondary weapon slot (C++ WeaponSet SECONDARY).
    pub secondary_weapon: Option<Box<Weapon>>,
    /// Tertiary weapon slot (C++ WeaponSet TERTIARY).
    ///
    /// A missing value is intentionally distinct from PRIMARY: callers must
    /// never turn an unavailable/manual tertiary command into a primary shot.
    pub tertiary_weapon: Option<Box<Weapon>>,
    /// Object-owned C++ weapon conditions and their per-frame state.
    pub bonuses: bonuses::WeaponBonusState,
    pub upgrades: AppliedUpgrades,
    pub firing: WeaponControl,
    pub discharge: DischargeHistory,
}

#[derive(Debug, Clone, Default)]
pub struct TargetOrders {
    /// Current target
    pub target: Option<ObjectId>,
    /// Target location for ground attacks
    pub target_location: Option<Vec3>,
    /// Force attack mode
    pub force_attack: bool,
}

#[derive(Debug, Clone)]
pub struct ActorDisplay {
    pub selection_radius: f32,
    pub visual_object_generation: u64,
    /// Per-admission weak lease target for renderer-local state. Presentation
    /// snapshots retain a strong clone while frozen; when the object and its
    /// snapshots retire, RenderPipeline can reclaim generation state without
    /// dropping culled-but-live objects.
    pub visual_draw_identity_token: std::sync::Arc<()>,
    pub collapse: StructuralMotion,
    pub sounds: SoundPlayback,
    pub appearance: DrawableAppearance,
    pub visuals: DrawPublication,
}

#[derive(Debug, Clone)]
pub struct ActorAbilities {
    /// Recharge clocks and scripted targets of the special powers an object owns.
    pub special_powers: Rare<SpecialPowerTimers>,
    pub powers: PowerActivation,
    pub interactions: CaptureActions,
}

#[derive(Debug, Clone, Default)]
pub struct ActorAircraft {
    /// C++ ChinookAIUpdate (flight status / auto-land / evac / combat drop).
    pub chinook_ai: Option<Box<generals_sim::chinook::ChinookAi>>,
    /// C++ JetAIUpdate targeting, takeoff and return to base.
    pub jet_ai: Rare<HostJetAi>,
    pub flights: FlightMission,
}

#[derive(Debug, Clone, Default)]
pub struct ActorEffects {
    /// Bombs, shells, flares and charges, and the planes that carry them.
    pub payload: Rare<PayloadState>,
    /// Short-lived objects that stand for a fire, a toxic cloud, a beam or a map marker.
    pub area_effect: Rare<AreaEffectState>,
    /// Mine, demo trap or timed demo charge.
    pub mine_data: Option<Box<crate::game_logic::host_mines::HostMineData>>,
}

#[derive(Debug, Clone)]
pub struct ActorSensors {
    /// StealthDetectorUpdate configuration and current scan deadline.
    pub detector: Rare<generals_sim::stealth_detector::DetectorState>,
    pub stealth_update: generals_sim::object::stealth_update::StealthUpdateRuntime,
    /// What a disguised unit looks like now, and what it is turning into.
    pub disguise: Rare<DisguiseState>,
    pub concealment: StealthAccess,
    pub vision: SightProjection,
}

#[derive(Debug, Clone)]
pub struct ActorTurrets {
    /// C++ TurretAI pose / state-machine (primary turret, index 0).
    pub turret_ai: turret_ai_state::TurretAiState,
    pub(crate) turret_runtime: turret_runtime::HostTurretExtra,
    /// C++ `AIUpdateInterface::m_turretAI[TURRET_ALT]` (AIUpdate.cpp:112-113):
    /// second TurretAI seeded from the `AltTurret` block. Index 0 stays
    /// `turret_runtime`; `None` for primary-only templates.
    pub(crate) alt_turret_runtime: Option<Box<turret_runtime::HostTurretExtra>>,
    /// C++ `m_turretAI[TURRET_ALT]` pose / state-machine memory.
    /// Paired with `alt_turret_runtime`; `None` for
    /// primary-only templates. In-memory only
    /// so primary save shape is unchanged.
    pub(crate) alt_turret_ai: Option<Box<turret_ai_state::TurretAiState>>,
}

#[derive(Debug, Clone)]
pub struct ActorCondition {
    pub damage: DamageResponse,
    pub healing: HealingSources,
}

impl ActorArmament {
    /// First concrete WeaponSet slot currently bound on this object.
    pub fn first_available_slot(&self) -> Option<u8> {
        [0u8, 1u8, 2u8]
            .into_iter()
            .find(|slot| self.slot(*slot).is_some())
    }
    /// The concrete slot currently selected for an attack.
    ///
    /// A weapon lock is authoritative over the displayed active slot.  This
    /// returns `None` instead of falling back when a restored or otherwise
    /// invalid slot is requested, so an explicit TERTIARY command can never
    /// silently discharge PRIMARY.
    pub fn selected_slot(&self) -> Option<u8> {
        let slot = if self.firing.weapon_lock_type != WeaponLockType::NotLocked {
            self.firing.weapon_lock_slot
        } else {
            self.firing.active_weapon_slot
        };
        self.slot(slot).map(|_| slot)
    }
    pub fn slot(&self, slot: u8) -> Option<&Weapon> {
        match slot {
            0 => self.weapon.as_ref(),
            1 => self.secondary_weapon.as_deref(),
            2 => self.tertiary_weapon.as_deref(),
            _ => None,
        }
    }
    pub fn slot_mut(&mut self, slot: u8) -> Option<&mut Weapon> {
        match slot {
            0 => self.weapon.as_mut(),
            1 => self.secondary_weapon.as_deref_mut(),
            2 => self.tertiary_weapon.as_deref_mut(),
            _ => None,
        }
    }
}

impl ActorTurrets {
    pub(super) fn from_template(template: &ThingTemplate) -> Self {
        use super::turret_ai_state::TurretAiState;
        use super::turret_runtime::HostTurretExtra;
        use super::turret_spawn::{
            turret_spawn_alt_for_thing_template, turret_spawn_for_thing_template,
        };

        let primary = turret_spawn_for_thing_template(template);
        let alternate = turret_spawn_alt_for_thing_template(template);
        Self {
            turret_ai: TurretAiState::from_spawn(&primary),
            turret_runtime: HostTurretExtra::from_spawn(&primary),
            alt_turret_runtime: alternate
                .as_ref()
                .map(HostTurretExtra::from_spawn)
                .map(Box::new),
            alt_turret_ai: alternate
                .as_ref()
                .map(TurretAiState::from_spawn)
                .map(Box::new),
        }
    }
}
