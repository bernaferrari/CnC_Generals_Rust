use super::*;
use super::{dozer_tasks, runtime_attachment};

/// A live simulation actor. Flat serde names are for JSON interchange.
/// Binary saves use explicit ObjectSnapshot records and their continuations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Object {
    /// Base Thing functionality
    // All pose mutation runs through Object operations; readers receive an immutable view.
    pub(super) thing: Thing,
    /// Authoritative flags updated by construction, script and command execution.
    #[serde(default)]
    pub(crate) core: generals_sim::object::ObjectCore,
    /// Unique identifier
    pub id: ObjectId,
    /// Team ownership
    pub team: Team,
    /// Saved through the SpawnBehavior roster continuation.
    #[serde(skip)]
    pub(crate) spawn_behavior: Rare<generals_sim::object::spawn_behavior::SpawnBehaviorState>,
    /// Controlling player.  `team` is faction/template identity and is not a
    /// unique owner in same-faction skirmishes.
    #[serde(default)]
    pub owner_player_id: Option<u32>,
    /// C++ Team instance name (`Team::getName`) for script team overrides.
    #[serde(default)]
    pub team_instance_name: String,
    /// Session-owned runtime identity; restored from the validated team roster.
    /// Names select authored definitions but do not identify sibling instances.
    #[serde(skip)]
    pub(crate) team_instance_id: Option<u32>,
    /// Object name
    pub name: String,
    /// Object status
    pub status: ObjectStatus,
    /// Things an object does once, when it dies.
    #[serde(default)]
    pub death_effects: Rare<DeathEffects>,
    /// C++ ModelConditionFlags residual bits (ALLOW_SURRENDER-off index layout).
    #[serde(default)]
    pub model_condition_bits: u128,
    /// C++ RebuildHoleBehavior per-object runtime (module presence,
    /// `m_rebuildTemplate`, worker-wait clock deadline, `m_spawnerObjectID`,
    /// `m_workerID`, `m_reconstructingID`).
    #[serde(default)]
    pub rebuild_hole: Rare<generals_sim::rebuild_hole::RebuildHoleState>,
    /// C++ Object::m_producerID (hole is producer of reconstructing building).
    pub producer_id: Option<ObjectId>,
    #[serde(flatten)]
    pub construction: Construction,
    /// Canonical requested/entered Dozer task owner, initialized with Object.
    #[serde(default)]
    pub dozer_tasks: Rare<dozer_tasks::DozerTasks>,
    #[serde(flatten)]
    pub supply: Supply,
    #[serde(flatten)]
    pub docking: Docking,
    /// C++ `RailedTransportAIUpdate` runtime (`m_inTransit`,
    /// `m_waypointDataLoaded`, `m_currentPath`, `m_path[0..m_numPaths]`).
    #[serde(default)]
    pub railed_transit: Rare<generals_sim::railed_transport::RailedTransitState>,
    /// Mutable RailedTransportDockUpdate state belongs to this object.
    #[serde(default)]
    pub(crate) railed_dock: Rare<generals_sim::railed_transport::RailedDockState>,
    /// C++ PhysicsBehavior shock rotation, stun, contact, and authored shock
    /// tuning continuation.
    #[serde(default)]
    pub shock: generals_sim::shock::ShockPhysicsState,
    /// Present once the shared rigid physics owns this body: a wreck, a hull
    /// in its last seconds, or a piece of either.
    #[serde(default)]
    pub loose: Option<Box<generals_sim::body::loose::Loose>>,
    /// C++ movement yield-negotiation (m_moveOutOfWay1/2 and friends).
    #[serde(default)]
    pub movement_yield: generals_sim::movement_yield::MovementYieldState,
    /// C++ PhysicsBehavior runtime friction modifiers and airborne/contact flags.
    /// Authored friction and mass live in [`BodyPhysics`].
    #[serde(default)]
    pub physics_motion: generals_sim::physics_motion::PhysicsMotionState,
    /// Sim-owned plain-data ActiveBody ledger. The compatibility `Deref`
    /// facade below keeps the legacy flat field paths (`object.health`,
    /// `object.subdual_damage`, ...) while this nested value is the single
    /// stored owner.
    pub active_body_ledger: generals_sim::object::active_body::ActiveBodyLedger,
    /// Movement system
    pub movement: Movement,
    /// Experience system
    pub experience: Experience,
    /// C++ ExperienceTracker::m_experienceSink — forward kill XP to this object.
    #[serde(default)]
    pub experience_sink: Option<ObjectId>,
    /// C++ ExperienceTracker::m_experienceScalar (ctor 1.0).
    #[serde(default = "default_experience_scalar")]
    pub experience_scalar: f32,
    /// Primary weapon
    pub weapon: Option<Weapon>,
    /// Secondary weapon slot (C++ WeaponSet SECONDARY).
    #[serde(default)]
    pub secondary_weapon: Option<Weapon>,
    /// Tertiary weapon slot (C++ WeaponSet TERTIARY).
    ///
    /// A missing value is intentionally distinct from PRIMARY: callers must
    /// never turn an unavailable/manual tertiary command into a primary shot.
    #[serde(default)]
    pub tertiary_weapon: Option<Weapon>,
    /// Current target
    pub target: Option<ObjectId>,
    /// Building-specific data (present for structures)
    pub building_data: Option<Box<BuildingData>>,
    /// Resource storage for buildings
    pub stored_resources: Resources,
    /// Canonical retained AI state belongs to this admitted Object.
    pub(crate) unit_ai_runtime: generals_sim::object::ai::UnitAiState,
    // Command system compatibility fields
    /// Object type identifier
    pub object_type: ObjectType,
    /// Template name for identification
    pub template_name: String,
    /// Target location for ground attacks
    pub target_location: Option<Vec3>,
    /// Force attack mode
    pub force_attack: bool,
    pub selection_radius: f32,
    /// Tracked occupants for transports/garrisons
    pub occupants: Vec<ObjectId>,
    /// Recharge clocks and scripted targets of the special powers an object owns.
    #[serde(default)]
    pub special_powers: Rare<SpecialPowerTimers>,
    /// C++ ChinookAIUpdate (flight status / auto-land / evac / combat drop).
    #[serde(default)]
    pub chinook_ai: Option<Box<generals_sim::chinook::ChinookAi>>,
    /// C++ parity (Object::m_containedBy): when this unit is inside a
    /// transport/garrison, stores the container's ID.  None when free.
    pub contained_by: Option<ObjectId>,
    #[serde(skip)]
    pub visual_object_generation: u64,
    /// Per-admission weak lease target for renderer-local state. Presentation
    /// snapshots retain a strong clone while frozen; when the object and its
    /// snapshots retire, RenderPipeline can reclaim generation state without
    /// dropping culled-but-live objects.
    #[serde(skip)]
    pub visual_draw_identity_token: std::sync::Arc<()>,
    /// Immutable attachment identity, equivalent to original m_partitionData's
    /// owner. No ambient selection or mutable state is reachable through it.
    #[serde(skip)]
    pub(crate) partition_namespace: runtime_attachment::RuntimeAttachment<()>,
    /// C++ `Object::m_layer` — bridge/deck vs ground. Copied onto riders at exit.
    #[serde(default = "default_pathfind_layer_ground")]
    pub pathfind_layer: u8,
    /// Receiving authored module continuation, serialized in the versioned roster.
    #[serde(skip)]
    pub(crate) native_die_runtime: crate::game_logic::native_die_definition::NativeDieRuntime,
    #[serde(skip)]
    pub(crate) native_lifecycle:
        Option<crate::game_logic::native_lifecycle::NativeLifecycleRuntime>,
    /// C++ SlowDeathBehavior residual; the serde state itself is sim-owned.
    #[serde(default)]
    pub slow_death: Option<Box<generals_sim::object::slow_death::HostSlowDeathData>>,
    /// Bombs, shells, flares and charges, and the planes that carry them.
    #[serde(default)]
    pub payload: Rare<PayloadState>,
    /// Short-lived objects that stand for a fire, a toxic cloud, a beam or a map marker.
    #[serde(default)]
    pub area_effect: Rare<AreaEffectState>,
    /// C++ JetAIUpdate targeting, takeoff and return to base.
    #[serde(default)]
    pub jet_ai: Rare<HostJetAi>,
    /// Mine, demo trap or timed demo charge.
    pub mine_data: Option<Box<crate::game_logic::host_mines::HostMineData>>,
    /// StealthDetectorUpdate configuration and current scan deadline.
    #[serde(default)]
    pub detector: Rare<generals_sim::stealth_detector::DetectorState>,
    #[serde(default)]
    pub stealth_update: generals_sim::object::stealth_update::StealthUpdateRuntime,
    /// What a disguised unit looks like now, and what it is turning into.
    #[serde(default)]
    pub disguise: Rare<DisguiseState>,
    /// Object-owned C++ weapon conditions and their per-frame state.
    #[serde(default)]
    pub bonuses: bonuses::WeaponBonusState,
    /// C++ TurretAI pose / state-machine (primary turret, index 0).
    #[serde(default)]
    pub turret_ai: turret_ai_state::TurretAiState,
    #[serde(skip)]
    pub(crate) turret_runtime: turret_runtime::HostTurretExtra,
    /// C++ `AIUpdateInterface::m_turretAI[TURRET_ALT]` (AIUpdate.cpp:112-113):
    /// second TurretAI seeded from the `AltTurret` block. Index 0 stays
    /// `turret_runtime`; `None` for primary-only templates.
    #[serde(skip)]
    pub(crate) alt_turret_runtime: Option<Box<turret_runtime::HostTurretExtra>>,
    /// C++ `m_turretAI[TURRET_ALT]` pose / state-machine memory.
    /// Paired with `alt_turret_runtime`; `None` for
    /// primary-only templates. In-memory only
    /// so primary save shape is unchanged.
    #[serde(skip)]
    pub(crate) alt_turret_ai: Option<Box<turret_ai_state::TurretAiState>>,
    /// Between a supply pile and home, see [`Object::works_beside`]. Never saved.
    pub(crate) on_supply_run: bool,

    #[serde(flatten)]
    pub surface: SurfaceContact,
    #[serde(flatten)]
    pub collision: CollisionResponse,
    #[serde(flatten)]
    pub blocking: BlockedMovement,
    #[serde(flatten)]
    pub physics: BodyPhysics,
    #[serde(flatten)]
    pub locomotor: LocomotorState,
    #[serde(flatten)]
    pub navigation: RouteIntent,

    #[serde(flatten)]
    pub upgrades: AppliedUpgrades,
    #[serde(flatten)]
    pub firing: WeaponControl,
    #[serde(flatten)]
    pub discharge: DischargeHistory,
    #[serde(flatten)]
    pub powers: PowerActivation,
    #[serde(flatten)]
    pub damage: DamageResponse,
    #[serde(flatten)]
    pub demise: DeathSequence,
    #[serde(flatten)]
    pub healing: HealingSources,

    #[serde(flatten)]
    pub production: ProductionState,
    #[serde(flatten)]
    pub interactions: CaptureActions,
    #[serde(flatten)]
    pub passengers: PassengerHandling,
    /// C++ `RiderChangeContain` active rider binding and scuttle state.
    /// This named component keeps its 128-bit model mask out of Serde's
    /// flattened map buffer, which cannot deserialize u128 values.
    #[serde(default)]
    pub rider_change: Rare<generals_sim::rider_change::RiderChangeState>,
    #[serde(flatten)]
    pub orders: OrderPolicy,
    #[serde(flatten)]
    pub collapse: StructuralMotion,
    #[serde(flatten)]
    pub flights: FlightMission,
    #[serde(flatten)]
    pub squad: GroupMembership,
    #[serde(flatten)]
    pub concealment: StealthAccess,
    #[serde(flatten)]
    pub vision: SightProjection,

    #[serde(flatten)]
    pub sounds: SoundPlayback,
    #[serde(flatten)]
    pub appearance: DrawableAppearance,
    #[serde(flatten)]
    pub visuals: DrawPublication,
}

/// Stage-1 compatibility facade for the sim-owned ActiveBody ledger.
///
/// This is intentionally not a general smart-pointer abstraction: it exists
/// only so the hundreds of legacy `object.health` / `object.subdual_damage`
/// field paths continue to name the single nested owner while the body/damage
/// migration proceeds. New or persistence-owned code should prefer the
/// explicit `active_body_ledger` path.
impl std::ops::Deref for Object {
    type Target = generals_sim::object::active_body::ActiveBodyLedger;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.active_body_ledger
    }
}

impl std::ops::DerefMut for Object {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.active_body_ledger
    }
}
