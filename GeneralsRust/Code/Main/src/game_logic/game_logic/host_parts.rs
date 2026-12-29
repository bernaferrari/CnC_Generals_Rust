pub(crate) struct SimulationWork {
    pub(crate) tick_work: TickWork,
    pub(crate) snapshot_cache: SnapshotCache,
    pub(crate) object_lifecycle_callback_depth: u32,
    /// Reject a nested step on this same instance; it never selects read authority.
    pub(in crate::game_logic) host_logic_step_active: bool,
    pub(crate) frame_scratch: FrameScratch,
    /// What went wrong in this match and was left behind.
    pub(crate) faults: crate::game_logic::faults::Faults,
    pub(super) last_fixed_step_diagnostics: FixedStepDiagnostics,
    /// C++ `m_sleepyUpdates` host (`GameLogic.cpp:3699-3740`).
    pub(super) recurring_updates: generals_sim::recurring::RecurringUpdates,
}

pub(crate) struct WorldView {
    /// Single logical camera target and native impulse, shared by client input
    /// and synchronous FX. Construction never publishes this session state.
    pub(crate) session_view: crate::presentation_frame::SessionView,
    pub(crate) draw_effects: ObjectDrawEffects,
    /// Canonical C++ Radar state for this match; construction publishes nothing.
    pub(crate) radar: game_engine::common::system::radar::RadarSystem,
    pub(crate) radar_map:
        crate::game_logic::game_logic::world_objects::radar_live::HostRadarMapState,
    pub(crate) display_options: DisplayOptions,
    /// Runtime-only world identity so recycled ObjectIds cannot inherit a stale plan.
    pub(in crate::game_logic) visual_world_epoch: u64,
    pub(super) next_visual_object_generation: u64,
    /// Immutable identity token copied into presentation values. Runtime
    /// W3DModelDraw playback belongs to RenderPipeline, keeping GameLogic Send.
    pub(crate) live_draw_playback_world: Arc<()>,
    pub(super) terrain_visuals: TerrainVisuals,
}

pub struct SimulationRules {
    pub(crate) match_rules: MatchRules,
    pub(crate) combat_rules: CombatRules,
    /// Rust-only movement and contact rules for this match; Classic is exact C++.
    pub(crate) motion_rules: generals_sim::world_rules::MotionRules,
    /// Immutable attack priority rows used by combat at the frame boundary.
    pub(crate) combat_priorities:
        std::collections::HashMap<String, std::sync::Arc<AttackPriorityInfo>>,
    /// C++ TAiData::m_enableRepulsors (AI.ini EnableRepulsors).
    pub enable_repulsors: bool,
    /// C++ TAiData::m_retaliateFriendsRadius (default 120).
    pub retaliate_friends_radius: f32,
    /// C++ TAiData::m_maxRetaliateDistance (default 210).
    pub max_retaliate_distance: f32,
}

pub struct WorldDefinitions {
    pub(crate) map_definitions: MapDefinitions,
    pub(crate) player_setup: PlayerSetup,
    pub(crate) object_content: ObjectContent,
    /// Thing templates registry
    pub templates: HashMap<String, ThingTemplate>,
    pub(crate) template_cache: TemplateCache,
}

pub(crate) struct Battlefield {
    pub(crate) environment: MatchEnvironment,
    pub(super) vision: VisionPass,
    pub(crate) area_queries: TriggerAreaQueries,
    pub(super) bounds: WorldBounds,
    pub(super) terrain: Option<super::terrain::TerrainData>,
}

pub struct ScenarioState {
    pub(crate) map_load: MapLoad,
    pub(in crate::game_logic) victory: MatchVictory,
    /// Script execution tracking
    pub scripts_loaded: bool,
    pub mission_script_counter: u32,
    pub(crate) scripting: MatchScripts,
    pub(super) objectives: MissionObjectives,
}

pub(crate) struct WorldDependencies {
    /// Main-owned terrain, shroud and visual services; no Core AI.
    /// Created inertly and installed as the active bundle at the world-start
    /// boundaries (`reset` for
    /// staged candidates, staged-world commit); on world drop the bundle is
    /// popped from the active stack, reinstating the bundle this one
    /// displaced (see `install_as_active_stores` and
    /// `impl Drop for GameLogic`).
    pub(crate) world_services: std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
    /// Main runtime bag (assets, command system, host logs). Bound with the
    /// world for this instance's free-function bridges; no process fallback.
    pub(crate) main_services: std::sync::Arc<crate::main_services::MainServices>,
    /// This world borrows its application's mounted assets. Asset workers
    /// synchronize the manager itself; only GameLogic can replace this handle.
    pub(super) application_assets:
        Option<std::sync::Arc<std::sync::Mutex<crate::assets::AssetManager>>>,
}

pub(crate) struct MatchRoster {
    /// Ordered AIGroup membership owned by this simulation session.
    pub(crate) ai_groups: super::ai_group_owner::AiGroupOwner,
    /// Canonical player state, including supplies, power, sciences and selection.
    pub(super) players: game_engine::common::fast_hash::FxHashMap<u32, Player>,
    /// The one client-local player selected for this receiving session.
    pub(super) local_player_id: Option<u32>,
    /// Object ID counter
    pub(super) object_ids: generals_sim::object::ObjectIds,
    /// C++ TheAI next formation id (starts at 1; 0 = none).
    pub(super) next_formation_id: u32,
}

pub(crate) struct WorldEconomy {
    pub(crate) income: IncomeSources,
    pub(crate) infrastructure: TransportInfrastructure,
    pub(super) gathering: GatheringEvents,
    /// C++ BuildAssistant m_sellList.
    pub(super) sell_list: generals_sim::production::StructureSales,
}

pub(crate) struct MatchTiming {
    /// Simulation frame counter
    pub(crate) frame: u32,
    /// Recorder playback handoff and CRC cadence for this game only. Created
    /// inertly; live callback binding occurs when the host drives this world.
    pub(crate) replay_pending: crate::command_system::ReplayPendingState,
    /// The session owns this stream. Legacy synchronous callbacks borrow it.
    pub(crate) logic_random: game_engine::common::random_value::SessionRandom,
    /// Explicitly selected match/replay seed; reset restarts this stream only.
    pub(crate) logic_base_seed: u32,
    /// Game paused state
    pub(super) is_paused: bool,
    /// Time tracking
    pub(super) simulation_clock: generals_sim::time::SimulationClock,
}

pub(crate) struct TransportOperations {
    pub(super) transports: TransportUnits,
    pub(crate) field_operations: FieldOperations,
    /// Standing hulls the last batch of routes went around: middle, heading, half size.
    /// Later routes still go around them, so a saved game keeps them.
    pub(crate) parked_hulls: Vec<[glam::Vec2; 3]>,
    pub(crate) healing: ArmyHealing,
    pub(in crate::game_logic) airfields: Airfields,
}

pub(crate) struct WeaponSystems {
    pub(crate) gunnery: Gunnery,
    /// Host combat particle registry (kill/fire → observably registered systems).
    pub(in crate::game_logic) combat_particles:
        crate::game_logic::combat_particles::CombatParticleHost,
    pub(in crate::game_logic) warheads: WarheadModules,
    pub(crate) bombs: BombAndFireEffects,
    pub(super) contamination: ContaminationWeapons,
    pub(crate) weapon_fire: WeaponFire,
    /// Combat system for parallel projectile processing
    pub(crate) combat_system: CombatSystem,
}

pub(crate) struct SpecialOperations {
    /// Host superweapon strike (DaisyCutter / A10 / ScudStorm / ParticleCannon /
    /// NuclearMissile / AnthraxBomb / SpectreGunship / CarpetBomb / ArtilleryBarrage /
    /// CruiseMissile). Queues on DoSpecialPower and completes with area damage —
    /// NuclearMissile also spawns residual radiation; AnthraxBomb also spawns residual
    /// toxin; SpectreGunship spawns residual orbit damage ticks; CarpetBomb applies
    /// delayed multi-point line damage; ArtilleryBarrage applies delayed multi-shell
    /// scatter damage; CruiseMissile applies delayed loft + MOAB area damage.
    /// Fail-closed vs full retail.
    pub(crate) special_power_strikes:
        crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistry,
    pub(crate) deployments: PowerDeployments,
    pub(crate) deliveries: PayloadFlights,
    pub(crate) tactical_powers: TacticalPowers,
    pub(crate) recon: Reconnaissance,
    /// Host America Countermeasures (aircraft flare diversion).
    /// CountermeasureFlare SpecialObject spawn residual closed.
    pub(crate) countermeasures: generals_sim::combat::countermeasures::CountermeasuresRegistry,
    pub(crate) unit_abilities: UnitAbilities,
}

pub(crate) struct UnitBehaviors {
    pub(super) upgrade_effects: UpgradeEffects,
    pub(super) behavior_modules: UnitBehaviorModules,
    /// AI Management System
    pub(crate) ai_manager: AIManager,
}

pub struct WorldSelection {
    /// Currently selected objects (used by UI)
    /// Native local drawable selection; replicated player command lists are separate.
    pub selected_objects: Vec<ObjectId>,
    pub(crate) selection_changed_frame: u32,
}

pub(crate) struct MissionPresentation {
    pub(super) alerts: PlayerAlerts,
    pub(super) script_view: ScriptedView,
    pub(super) script_hud: ScriptedHud,
    pub(crate) beacons: MatchBeacons,
    pub(super) cinematics: Cinematics,
}
