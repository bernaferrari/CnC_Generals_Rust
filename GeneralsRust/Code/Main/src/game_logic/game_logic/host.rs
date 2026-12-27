//! Mechanical split from `game_logic/game_logic.rs`. No behavior change.
#![allow(non_snake_case, unused_imports, dead_code)]
use super::authority::*;
use super::construct::*;
use super::crate_tick::*;
use super::player::*;
use super::prelude::*;
use super::script_camera::*;
use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CampaignSessionKind {
    #[default]
    None,
    Campaign,
    Challenge,
}

/// Accepted immutable host template baseline restored before map overrides.
/// Uses lazy copy-on-write (`MatchesLive`) so worlds without Map.ini overrides
/// never hold a duplicate 2,115-entry `HashMap<String, ThingTemplate>` in RAM.
#[derive(Clone)]
pub(crate) enum ReceivingTemplateBaseline {
    MatchesLive,
    Snapshot(std::sync::Arc<HashMap<String, ThingTemplate>>),
}

/// Diagnostic counters only. Never serialized or consulted by simulation.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub(crate) struct TickWork {
    pub movement_us: u64,
    pub combat_us: u64,
    pub impacts_us: u64,
    pub partition_us: u64,
    pub vision_us: u64,
    pub scans: usize,
    pub contacts: usize,
    pub heat_rays: usize,
    pub air_merges: usize,
    pub busiest_contact: Option<(u32, usize)>,
}

/// Changes relative to the host's last complete draw. A stopped actor
/// still needs its final transform until that collection is replaced.
#[cfg(feature = "game_client")]
#[derive(Default)]
pub(crate) struct WorkerPoseChanges {
    pub(crate) retired: Vec<ObjectId>,
    pub(crate) settled: std::collections::BTreeSet<ObjectId>,
}

pub struct GameLogic {
    pub(crate) tick_work: TickWork,
    /// Only active during one worker batch. Every intermediate step uses
    /// the same collection, even if the renderer skipped an earlier step.
    #[cfg(feature = "game_client")]
    pub(crate) worker_pose_changes: Option<WorkerPoseChanges>,
    /// Single logical camera target and native impulse, shared by client input
    /// and synchronous FX. Construction never publishes this session state.
    pub(crate) session_view: crate::presentation_frame::SessionView,
    pub(crate) snapshot_lists: crate::presentation_frame::SnapshotLists,
    pub(crate) projected_shroud_cache: crate::fow_rendering::ProjectedShroudCache,
    pub(crate) cached_coarse_height_grid: Option<crate::presentation_frame::CachedCoarseHeightGrid>,
    /// Completed native render observations are valid only for this Object birth.
    pub(super) host_ghost_draws:
        HashMap<ObjectId, super::world_objects::fog_ghosts::CommittedHostGhostDraw>,
    /// Canonical C++ Radar state for this match; construction publishes nothing.
    pub(crate) radar: game_engine::common::system::radar::RadarSystem,
    pub(crate) radar_map:
        crate::game_logic::game_logic::world_objects::radar_live::HostRadarMapState,
    /// CPP GameLogic ctor/reset/Xfer: scoring permission belongs to this match.
    pub(super) is_scoring_enabled: bool,
    /// Effective immutable Weapon INI rows admitted for this receiving match.
    /// None retains the explicitly unmigrated bootstrap route; Some(empty) never substitutes it.
    pub(crate) weapon_definition_base:
        Option<generals_sim::weapon::WeaponCatalog>,
    /// Immutable SOLO WeaponBonus rows admitted with this session's weapon content.
    pub(crate) solo_weapon_bonus_set: generals_sim::weapon::WeaponBonusSet,
    /// Original application GameData values; map overrides are derived from this owner.
    pub(crate) combat_bonus_base: game_engine::common::ini::ini_game_data::CombatBonusRules,
    pub(crate) tunnel_capacity_base: i32,
    /// GameData SOLO health factors admitted with this receiving session.
    pub(crate) solo_player_health_bonus_for_difficulty: [[f32;
        game_engine::common::global_data::DIFFICULTY_COUNT];
        game_engine::common::global_data::PLAYERTYPE_COUNT],
    /// Global veterancy health factors admitted with this receiving session.
    pub(crate) veterancy_health_bonus: [f32; game_engine::common::global_data::LEVEL_COUNT],
    /// Effective ordered GameData SellPercentage admitted with this session.
    pub(crate) session_sell_percentage: f32,
    /// Immutable Multiplayer.ini beacon limit admitted with this session.
    /// Snapshot restoration inherits the receiving application's value.
    pub(crate) max_beacons_per_player: i32,
    pub(crate) weapon_definitions: Option<generals_sim::weapon::WeaponCatalog>,
    /// Application and effective map locomotor definitions belong to this match.
    /// An unadmitted fixture resolves in this GameLogic's own fallback catalog.
    pub(crate) locomotor_definition_base:
        Option<game_engine::common::ini::ini_locomotor::LocomotorStore>,
    pub(crate) locomotor_definitions:
        crate::game_logic::locomotor_bootstrap::ReceivingLocomotors,
    pub(crate) projectile_definitions:
        crate::game_logic::projectile_definitions::ProjectileDefinitions,
    pub(crate) terrain_definitions:
        std::sync::Arc<crate::game_logic::terrain_definitions::TerrainTypes>,
    /// Road and Bridge content belongs to the receiving session and map.
    pub(crate) terrain_road_definitions:
        crate::game_logic::terrain_definitions::TerrainRoadDefinitions,
    /// Immutable current Armor.ini definitions; None is the explicit mapless residual profile.
    pub(crate) armor_definitions:
        Option<std::sync::Arc<generals_sim::armor::ArmorDefinitions>>,
    pub(crate) object_lifecycle_callback_depth: u32,
    pub(crate) body_damage_definitions: crate::game_logic::body_damage_rules::BodyDamageDefinitions,
    /// Application and effective map DamageFX definitions for this session.
    pub(crate) damage_fx_base: game_engine::common::ini::ini_damage_fx::DamageFXStore,
    pub(crate) damage_fx_definitions: game_engine::common::ini::ini_damage_fx::DamageFXStore,
    pub(crate) lighting_definitions: crate::game_logic::lighting_rules::LightingDefinitions,
    pub(crate) physics_definitions: crate::game_logic::physics_rules::PhysicsDefinitions,
    /// Frame and tip of the latest lightning, for the picture only.
    pub(crate) last_bolt: Option<(u32, glam::Vec3)>,
    pub(in crate::game_logic) surface_work: generals_sim::environment::landscape::SurfaceWork,
    pub(crate) landscape: generals_sim::environment::landscape::Landscape,
    pub(crate) atmosphere: generals_sim::environment::atmosphere::Atmosphere,
    pub(crate) ground_surface: Option<crate::game_logic::ground_surface::GroundSurface>,
    /// Rust-only movement and contact rules for this match; Classic is exact C++.
    pub(crate) motion_rules: generals_sim::world_rules::MotionRules,
    pub(super) object_creation_lists: generals_sim::object_creation_list::ObjectCreationLists,
    pub(crate) production_energy: crate::game_logic::production_energy::ProductionEnergyDefinitions,
    pub(crate) power_bar_definitions: crate::game_logic::production_energy::PowerBarDefinitions,
    /// Ordered movement observations and completed frame output for this match.
    pub(crate) eva_announcements: crate::game_logic::host_eva_log::HostEvaAnnouncements,
    pub(crate) movement_events: crate::game_logic::movement_events::MovementEvents,
    pub(crate) construction_events: crate::game_logic::host_construction_log::ConstructionEvents,

    /// Ordered health transport and presentation receipts for this world.
    pub(crate) health_events: crate::game_logic::HostHealthEvents,

    /// Client tint history is scoped to this instance, including synthetic render IDs.
    #[cfg(feature = "game_client")]
    pub(crate) host_physics_visuals:
        crate::presentation_frame::physics_visual_host::HostPhysicsVisualState,
    pub(crate) drawable_tint_envelopes: crate::game_logic::DrawableTintEnvelopes,
    /// Original Map.ini/Solo.ini source when geometry came from an embedded save.
    pub(crate) map_definition_source: Option<String>,
    /// One-shot match-start chunky preload captured from this world's owning
    /// archive snapshot. The next load for the same requested identity consumes
    /// it; a mismatched or failed attempt drops it rather than reusing stale bytes.
    pub(crate) preloaded_owned_chunky_map:
        Option<(String, crate::game_logic::script_loader::OwnedChunkyMapPreload)>,
    pub(crate) weather_definition_updates:
        Vec<game_engine::common::ini::ini_weather::WeatherSetting>,
    /// Immutable AI definitions admitted by this match, including map overrides.
    pub(crate) ai_definitions: crate::game_logic::ai_definitions::AiDefinitions,
    /// Immutable runtime lookup catalog plus pristine map-restart baseline.
    /// Purchased/completed upgrades remain on receiving Players/Objects.
    pub(crate) upgrade_definitions: game_engine::common::system::upgrade::UpgradeCenter,
    pub(crate) upgrade_definition_base: game_engine::common::system::upgrade::UpgradeCenter,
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
    /// Trigger membership for this host world. Objects keep only a weak
    /// handle so pose changes update this owner's slots without selecting an
    /// ambient game instance.
    pub(crate) host_trigger_world:
        std::sync::Arc<std::sync::Mutex<crate::game_logic::ScriptTriggerWorld>>,
    /// Team prototypes, instances, ID counters, and deletion notifications for
    /// this match. C++ exposes this through `TheTeamFactory`; Rust keeps the
    /// mutable simulation data on the owning host world.
    pub(crate) team_factory: gamelogic::team::TeamFactoryHandle,
    /// Prepared map definitions in authored order, owned by this match. Runtime
    /// script state belongs to the session interpreter; no ambient SidesList.
    pub(crate) prepared_map_sides: generals_sim::sides::SidesList,
    pub(crate) prepared_player_controllers:
        crate::game_logic::player_controllers::PreparedControllers,
    /// Immutable attack priority rows used by combat at the frame boundary.
    pub(crate) combat_priorities:
        std::collections::HashMap<String, std::sync::Arc<AttackPriorityInfo>>,
    /// C++ `Team::m_commonAttackTarget` residual, keyed by team instance name.
    /// C++ TAiData::m_enableRepulsors (AI.ini EnableRepulsors).
    pub enable_repulsors: bool,
    /// C++ TAiData::m_retaliateFriendsRadius (default 120).
    pub retaliate_friends_radius: f32,
    /// C++ TAiData::m_maxRetaliateDistance (default 210).
    pub max_retaliate_distance: f32,
    /// Reject a nested step on this same instance; it never selects read authority.
    pub(in crate::game_logic) host_logic_step_active: bool,
    /// Canonical mutable Object values for this match. Ordinary reads, scripts,
    /// commands and save snapshots all borrow these same admitted objects.
    pub(crate) objects: HostObjectStore,
    /// Ordered AIGroup membership owned by this simulation session.
    pub(crate) ai_groups: super::ai_group_owner::AiGroupOwner,
    /// C++ `SupplyWarehouseCripplingBehavior` clocks, scoped to this game.
    pub(in crate::game_logic) warehouse_healing: generals_sim::resource_gathering::WarehouseHealing,
    pub(super) sightings: generals_sim::shroud::ObjectSightings,
    pub(super) vision_pass_cache: super::world_objects::HostVisionPassCache,
    /// Per-instance cache for `sync_live_state_particles` when no client view
    /// override is attached (`!has_client_view()`), avoiding per-frame bone
    /// queries and sync walks for stationary unchanged objects.
    pub(super) particle_bone_sync_cache: game_engine::common::fast_hash::FxHashMap<
        ObjectId,
        (u64, u128, [u32; 3], u32, bool, Option<u32>, usize),
    >,
    /// Per-instance scratch buffers reused across frames (never serialized).
    pub(super) particle_bone_owners_scratch:
        game_engine::common::fast_hash::FxHashMap<ObjectId, Vec<u32>>,
    pub(super) radar_sync_specs_scratch:
        Vec<game_engine::common::system::radar::RadarObjectInsert>,
    #[cfg(feature = "game_client")]
    pub(crate) surface_impacts: Vec<generals_sim::environment::blast::SurfaceImpact>,
    /// Conservative extra search radius for attachments beyond registered
    /// chassis cells. Derived from resident vehicle meshes, never serialized.
    pub(super) max_gun_reach: f32,
    pub(super) physics_ground_heights_scratch: Vec<(ObjectId, std::sync::Weak<()>, f32)>,
    pub(super) partition_contacts_scratch: super::partition_manager::ContactBatch,
    pub(super) movement_filtered_ids_scratch: Vec<ObjectId>,
    /// Optional per-tick flight observations for retail integration tests.
    #[cfg(test)]
    pub(crate) observed_flight_steps: Option<HashMap<ObjectId, Vec<f32>>>,
    pub(super) movement_mobile_ids_scratch: Vec<ObjectId>,
    pub(super) combat_armed_ids_scratch: Vec<ObjectId>,
    pub(super) physics_ground_cache_terrain_gen: u64,
    pub(super) physics_ground_cache:
        game_engine::common::fast_hash::FxHashMap<ObjectId, (u32, u32, u8, f32)>,
    pub(super) radar_live_cache_context: Option<(Option<u32>, bool, u32, u8)>,
    pub(super) radar_live_cache: game_engine::common::fast_hash::FxHashMap<
        ObjectId,
        (u64, [u32; 3], Option<u32>, u8, u16, Option<u32>, Option<u32>, u32, usize),
    >,

    /// Canonical player state, including supplies, power, sciences and selection.
    pub(super) players: game_engine::common::fast_hash::FxHashMap<u32, Player>,
    /// The one client-local player selected for this receiving session.
    pub(super) local_player_id: Option<u32>,
    // C++ GameLogic::m_rankPointsToAddAtGameStart, retained for restart/Xfer.
    pub(super) rank_points_to_add_at_game_start: i32,
    pub(super) rank_level_limit: i32,
    pub(super) command_overrides: generals_sim::command::CommandOverrides,
    /// Exact Campaign/Challenge PlayerTemplate binding for each host player.
    ///
    /// This is deliberately GameLogic session state rather than a `Player`
    /// field until the shared save schema owns its Xfer representation.  It is
    /// reset with a match, survives the existing SP/skirmish map-load preserve
    /// path, and never mutates GameNetwork.
    pub(super) player_template_bindings: HashMap<u32, PlayerTemplateIdentity>,
    /// Immutable PlayerTemplate definitions loaded for this application/session.
    pub(crate) player_template_definitions:
        Option<game_engine::common::rts::player_template::PlayerTemplateStore>,
    /// Immutable application definitions used by this session's skirmish admission.
    pub(crate) multiplayer_definitions:
        Option<std::sync::Arc<game_engine::common::ini::ini_multiplayer::MultiplayerSettings>>,
    /// Immutable once-resolved initial admission, distinct from current players.
    pub(crate) initial_skirmish_admission:
        Option<Box<crate::skirmish_config::saved_admission::SavedSkirmishAdmission>>,

    /// Script layout is determined by the replay's original controllers, even
    /// after a player takes over a different seat in the running match.
    pub(crate) replay_fork_origin:
        Option<Box<crate::skirmish_config::saved_admission::SavedSkirmishAdmission>>,

    /// Object ID counter
    pub(super) object_ids: generals_sim::object::ObjectIds,
    /// C++ TheAI next formation id (starts at 1; 0 = none).
    pub(super) next_formation_id: u32,

    /// C++ GameLogic::m_drawIconUI, owned by this match.
    pub(crate) draw_icon_ui: bool,
    /// C++ GameLogic::m_showBehindBuildingMarkers, including cinematic overrides.
    pub(crate) show_behind_building_markers: bool,
    /// C++ GameLogic::m_showDynamicLOD, read by the receiving display.
    pub(super) show_dynamic_lod: bool,

    /// Simulation frame counter
    pub(crate) frame: u32,
    /// Recorder playback handoff and CRC cadence for this game only. Created
    /// inertly; live callback binding occurs when the host drives this world.
    pub(crate) replay_pending: crate::command_system::ReplayPendingState,
    /// C++ `getFrameObjectsChangedTriggerAreas`: a synchronous, instance-owned
    /// stamp. Guard queries borrow `&self`; the stamp has no concurrent readers.
    pub(crate) frame_objects_changed_trigger_areas: std::cell::Cell<u32>,
    /// Host guard scans compare polygon occupants synchronously on this world.
    /// Ephemeral comparison state; reset/recreation discards it, not saved
    /// Object trigger membership or ENTERED/EXITED flags.
    pub(in crate::game_logic) host_guard_area_occupancy:
        std::cell::RefCell<HashMap<String, std::collections::BTreeSet<u32>>>,
    /// Per-world DockUpdate approach reservations and arrival state.
    /// Object cancellation epochs are reconciled before each queue observation.
    pub(super) host_dock_approach_queues: generals_sim::docking::DockApproachQueues,

    /// Next unused sequence for an actual accepted WeaponSet discharge.
    ///
    /// This is logical-world state, not renderer cadence. Sequence zero stays
    /// reserved for an Object with no accepted discharge marker.
    pub(super) next_weapon_discharge_sequence: u64,
    /// Host-only, presentation-facing accepted-discharge queue. It is not
    /// serialized: the durable Object marker + counter establish restore
    /// baselines, while pre-save transient cues must not replay after load.
    pub(super) weapon_discharge_log:
        crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeLog,
    /// Occupants and delayed effects of damaged buildings. Saved with their deadlines.
    pub(in crate::game_logic) crews: crate::game_logic::crew::Crews,
    /// What each soldier in a fight is up to.
    pub(crate) fieldcraft: crate::game_logic::fieldcraft::Fieldcraft,
    /// Crates from the sky, and who holds the ground around them.
    pub(crate) air_drops: crate::game_logic::air_drops::AirDrops,
    /// Players too weak to keep their last buildings hidden.
    pub(crate) last_bases: crate::game_logic::last_bases::LastBases,
    /// Standing hulls the last batch of routes went around: middle, heading, half size.
    /// Later routes still go around them, so a saved game keeps them.
    pub(crate) parked_hulls: Vec<[glam::Vec2; 3]>,
    /// What went wrong in this match and was left behind.
    pub(crate) faults: crate::game_logic::faults::Faults,
    pub(in crate::game_logic) hazard_hum: crate::game_logic::hazard_hum::HazardHum,
    /// Recent and pending rounds, also heard by bystanders.
    pub(crate) rounds: Vec<crate::game_logic::gunnery::Round>,
    /// Heavy shells on their way down: when, whose and where. Less than half a second, never saved.
    pub(in crate::game_logic) falling: Vec<(u32, ObjectId, Vec3)>,
    /// Recent muzzle and warhead energy, including blasts heard by bystanders.
    pub(crate) charges: Vec<crate::game_logic::gunnery::Charge>,
    /// Paths of rocket motors. Presentation only, never saved.
    pub(crate) wakes: Vec<crate::game_logic::gunnery::Flown>,
    /// Building hits used to determine whether a collapse ignites stored fuel.
    pub(crate) knocks: Vec<crate::game_logic::gunnery::Knock>,
    /// Recent collapses, including those that replace authored debris and survivors.
    pub(crate) falls: Vec<crate::game_logic::gunnery::Fall>,
    /// Runtime-only world identity so recycled ObjectIds cannot inherit a stale plan.
    pub(in crate::game_logic) visual_world_epoch: u64,
    pub(super) next_visual_object_generation: u64,
    /// Immutable identity token copied into presentation values. Runtime
    /// W3DModelDraw playback belongs to RenderPipeline, keeping GameLogic Send.
    pub(crate) live_draw_playback_world: Arc<()>,

    /// Game mode
    pub(super) game_mode: GameMode,
    /// Read-only admission classification for the current campaign session.
    /// This is not duplicated campaign progress; it survives until reset/restore.
    pub(crate) campaign_session_kind: CampaignSessionKind,

    /// Active skirmish/match rules (from skirmish UI config).
    pub(super) skirmish_rules: SkirmishRulesState,

    /// Game world dimensions
    pub(super) world_width: f32,
    pub(super) world_height: f32,
    pub(super) world_min: Vec3,
    pub(super) world_max: Vec3,

    /// Victory conditions subsystem (mirrors SAGE VictoryConditions)
    pub(super) victory_conditions: VictoryConditions,

    /// Presentation/diagnostic projection of the last completed victory update.
    /// Gameplay queries remain owned by VictoryConditions; this value never
    /// repairs or advances them. The mode prevents reads from a previous mode.
    pub(super) completed_victory_observation: Option<(GameMode, VictoryObservation)>,

    /// Objects to destroy at end of frame
    pub(super) objects_to_destroy: VecDeque<DestructionEvent>,

    /// Host combat particle registry (kill/fire → observably registered systems).
    pub(in crate::game_logic) combat_particles:
        crate::game_logic::combat_particles::CombatParticleHost,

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

    /// Host America Paradrop / Airborne.
    /// Queues on DoSpecialPower and spawns infantry after approach delay — fail-closed vs full OCL plane.
    pub(crate) host_paradrops: crate::game_logic::host_paradrop::HostParadropRegistry,

    /// Host GLA Rebel Ambush.
    /// C++ OCLSpecialPower::doSpecialPowerAtLocation creates on the fire frame.
    /// Science UpgradeOCL selects Ambush1/2/3 and Chem/Demo/Slth rebel templates.
    pub(super) host_ambushes: crate::game_logic::host_ambush::HostAmbushRegistry,
    #[cfg(test)]
    /// Residual: last SuperweaponCashHack requested science-tier amount.
    pub(super) last_cash_hack_request_amount: u32,
    #[cfg(test)]
    /// Residual: last SuperweaponCashHack stolen amount.
    pub(super) last_cash_hack_stolen_amount: u32,
    #[cfg(test)]
    /// Residual: last SuperweaponCrateDrop spawned crate count.
    pub(super) last_crate_drop_spawned: u32,

    /// Host USA Leaflet Drop.
    /// Queues on DoSpecialPower; after Delay disables enemy infantry/vehicles
    /// (DISABLED_EMP residual) — fail-closed vs full OCL B52 / LeafletContainer path.
    pub(crate) host_leaflet_drops: crate::game_logic::host_leaflet_drop::HostLeafletDropRegistry,

    /// Host GLA Sneak Attack.
    /// Queues on DoSpecialPower; after Lifetime delay spawns tunnel structure +
    /// residual shockwave damage — fail-closed vs full OCL Start animation / TunnelContain.
    pub(crate) host_sneak_attacks: generals_sim::sneak_attack::HostSneakAttackRegistry,

    /// Host upgrade queue/complete (Capture / FlashBang / TOW / SupplyLines).
    /// Completes research into unlocked_sciences and applies observable unit unlocks.
    pub(super) host_upgrades: crate::game_logic::host_upgrades::HostUpgradeRegistry,

    #[cfg(test)]
    /// Supply Lines economy: total bonus cash credited on drop-off deposits.
    /// Matches C++ SupplyCenterDockUpdate + Chinook `getUpgradedSupplyBoost` path.
    /// Fail-closed: not per-template INI boost matrix / WorkerShoes / multiplayer.
    pub(super) supply_lines_bonus_cash_total: u32,

    /// Host cash bounty (GLA SCIENCE_CashBounty → kill awards cash).
    /// Fail-closed: not full CashBountyPower palace module / floating text.
    pub(super) cash_bounty: crate::game_logic::host_cash_bounty::HostCashBountyRegistry,

    #[cfg(test)]
    /// Host garrison residual honesty counters (enter / exit / fire-from-garrison).
    /// Fail-closed: not C++ GarrisonContain fire-point bones or full weapon matrix.
    pub(super) garrison_enters: u32,
    #[cfg(test)]
    pub(super) garrison_exits: u32,
    #[cfg(test)]
    pub(super) garrison_fires: u32,

    #[cfg(test)]
    /// Host transport residual honesty counters (load / unload-all / evacuate).
    /// Fail-closed: not multi-door or Chinook air-transport path parity.
    pub(super) transport_loads: u32,
    #[cfg(test)]
    pub(super) transport_unloads: u32,

    #[cfg(test)]
    /// Host China Overlord BattleBunker residual honesty counters (enter / exit).
    /// Fail-closed: not full OverlordContain redirect / portable-structure spawn.
    pub(super) overlord_bunker_enters: u32,
    #[cfg(test)]
    pub(super) overlord_bunker_exits: u32,

    /// Host GLA Battle Bus residual honesty counters
    /// (load / unload / passenger fire / armed-riders weapon-set).
    /// Fail-closed: not SlowDeath undeath SECOND_LIFE / multi-door exit matrix.
    pub(super) battle_bus: crate::game_logic::host_battle_bus::HostBattleBusRegistry,
    /// C++ DeployStyleAIUpdate residual counters.
    pub(super) deploy_style_reg: crate::game_logic::host_deploy_style::HostDeployStyleRegistry,
    /// C++ TensileFormationUpdate residual counters.
    pub(super) tensile_formation_reg:
        crate::game_logic::host_tensile_formation::HostTensileFormationRegistry,
    /// C++ StatusBitsUpgrade residual counters.
    pub(super) status_bits_upgrade_reg:
        crate::game_logic::host_status_bits_upgrade::HostStatusBitsUpgradeRegistry,
    /// C++ BaseRegenerateUpdate residual counters.
    pub(super) base_regenerate_reg:
        crate::game_logic::host_base_regenerate::HostBaseRegenerateRegistry,
    /// C++ EnemyNearUpdate residual counters.
    /// C++ PassengersFireUpgrade residual counters.
    pub(super) passengers_fire_upgrade_reg:
        crate::game_logic::host_passengers_fire_upgrade::HostPassengersFireUpgradeRegistry,
    /// C++ AnimationSteeringUpdate residual counters.
    pub(super) animation_steering_reg:
        crate::game_logic::host_animation_steering::HostAnimationSteeringRegistry,
    /// C++ ActiveShroudUpgrade residual counters.
    pub(super) active_shroud_upgrade_reg:
        crate::game_logic::host_active_shroud_upgrade::HostActiveShroudUpgradeRegistry,
    /// C++ FloatUpdate residual counters.
    pub(super) float_update_reg: crate::game_logic::host_float_update::HostFloatUpdateRegistry,
    /// C++ ProneUpdate residual counters.
    pub(super) prone_update_reg: crate::game_logic::host_prone_update::HostProneUpdateRegistry,
    /// C++ RadiusDecalUpdate residual counters.
    pub(super) radius_decal_update_reg:
        crate::game_logic::host_radius_decal_update::HostRadiusDecalUpdateRegistry,
    /// C++ CheckpointUpdate residual counters.
    /// C++ SpectreGunshipDeploymentUpdate residual counters.
    pub(super) spectre_gunship_deployment_reg:
        crate::game_logic::host_spectre_gunship_deployment::HostSpectreGunshipDeploymentRegistry,
    /// C++ SmartBombTargetHomingUpdate residual counters.
    pub(super) smart_bomb_target_homing_reg:
        crate::game_logic::host_smart_bomb_target_homing::HostSmartBombTargetHomingRegistry,
    /// C++ OCLSpecialPower residual counters.
    pub(super) ocl_special_power_reg:
        crate::game_logic::host_ocl_special_power::HostOclSpecialPowerRegistry,
    /// Dynamic debris LOD for this world’s parsed ObjectCreationList entries.
    pub(in crate::game_logic) debris_lod: generals_sim::debris::DebrisLodState,
    /// C++ OCL FireWeaponNugget + AttackNugget.
    pub(super) ocl_fire_weapon_attack_reg:
        crate::game_logic::host_ocl_fire_weapon_attack::HostOclFireWeaponAttackRegistry,
    /// C++ FuelAir gas SlowDeathBehavior.
    pub(super) fuel_air_gas_reg:
        crate::game_logic::host_fuel_air_gas_slow_death::HostFuelAirGasRegistry,
    /// C++ NeutronMissileUpdate residual counters.
    pub(super) neutron_missile_update_reg:
        crate::game_logic::host_neutron_missile_update::HostNeutronMissileUpdateRegistry,
    /// C++ ScudStormMissile ballistic flight residual counters.
    pub(super) scud_storm_missile_flight_reg:
        crate::game_logic::host_scud_storm_missile_flight::HostScudStormMissileFlightRegistry,
    /// C++ CarpetBomb DeliverPayload residual counters.
    pub(crate) carpet_bomb_flight_reg:
        crate::game_logic::host_carpet_bomb_flight::HostCarpetBombFlightRegistry,
    /// C++ ArtilleryBarrage DeliverPayload residual counters.
    pub(crate) artillery_barrage_flight_reg:
        crate::game_logic::host_artillery_barrage_flight::HostArtilleryBarrageFlightRegistry,
    /// C++ A10Thunderbolt DeliverPayload residual counters.
    pub(crate) a10_strike_flight_reg:
        generals_sim::a10_delivery::A10DeliveryRegistry,
    /// C++ DaisyCutter DeliverPayload residual counters.
    pub(crate) daisy_cutter_flight_reg:
        crate::game_logic::host_daisy_cutter_flight::HostDaisyCutterFlightRegistry,
    /// C++ AnthraxBomb DeliverPayload residual counters.
    pub(crate) anthrax_bomb_flight_reg:
        crate::game_logic::host_anthrax_bomb_flight::HostAnthraxBombFlightRegistry,
    /// C++ ClusterMines DeliverPayload residual counters.
    pub(crate) cluster_mines_flight_reg:
        generals_sim::delivery_flight::ClusterMinesFlightRegistry,
    /// C++ EMPPulse DeliverPayload residual counters.
    pub(crate) emp_pulse_flight_reg:
        crate::game_logic::host_emp_pulse_flight::HostEmpPulseFlightRegistry,
    /// C++ CommandButtonHuntUpdate residual counters.
    pub(super) command_button_hunt_reg:
        crate::game_logic::host_command_button_hunt::HostCommandButtonHuntRegistry,
    /// C++ PreorderCreate residual counters.
    pub(super) preorder_create_reg:
        crate::game_logic::host_preorder_create::HostPreorderCreateRegistry,
    /// C++ UpgradeDie residual removals.
    pub(super) upgrade_die_reg: crate::game_logic::host_upgrade_die::HostUpgradeDieRegistry,

    /// Host GLA Tunnel Network (TunnelContain shared MaxTunnelCapacity=10).
    /// Enter any allied tunnel; exit/evacuate at any allied tunnel (cross-tunnel).
    /// Last-tunnel cave-in, heal, and GuardTunnelNetwork nemesis are live.
    pub(crate) tunnel_network: crate::game_logic::host_tunnel_network::HostTunnelNetworkRegistry,

    /// C++ CaveSystem + CaveContain shared CaveIndex tracker.
    pub(super) cave_system: generals_sim::cave::CaveSystem,
    pub(crate) railroad: crate::game_logic::host_railroad::HostRailroadRegistry,
    pub(crate) railed_waypoints: Vec<crate::game_logic::host_railroad::HostWaypointSnap>,

    /// C++ BridgeBehavior scaffolding + rubble restamp/splat.
    pub(crate) bridge_behavior: generals_sim::bridge_behavior::HostBridgeBehaviorRegistry,

    /// Host AirF Combat Chinook residual honesty counters
    /// (load / unload / passenger fire / armed-riders weapon-set).
    /// Fail-closed: not ChinookAIUpdate ropes / supply / rappel / combat drop.
    pub(super) combat_chinook: crate::game_logic::host_combat_chinook::HostCombatChinookRegistry,

    /// Host China Listening Outpost residual honesty counters
    /// (detect / load / unload / passenger fire / armed-riders / InitialPayload).
    /// Fail-closed: not IR FX / multi-door exit / RIDERS_ATTACKING uncloak matrix.
    pub(super) listening_outpost:
        crate::game_logic::host_listening_outpost::HostListeningOutpostRegistry,

    /// Host China Troop Crawler residual honesty counters
    /// (load / unload / initial payload / assault deploy / detect).
    /// Fail-closed: not multi-exit-path / HealthRegen / wounded retrieve matrix.
    pub(super) troop_crawler: crate::game_logic::host_troop_crawler::HostTroopCrawlerRegistry,

    #[cfg(test)]
    /// Host mine / demo-trap / timed demo-charge residual honesty counters.
    /// Fail-closed: not full MinefieldBehavior / DemoTrapUpdate / StickyBombUpdate.
    pub(super) mine_places: u32,
    #[cfg(test)]
    pub(super) mine_proximity_detonations: u32,
    #[cfg(test)]
    pub(super) mine_timed_detonations: u32,
    pub(super) mine_manual_detonations: u32,
    #[cfg(test)]
    /// Dozer/Worker safe mine-clear (DAMAGE_DISARM destroy without detonation).
    pub(super) mine_clears: u32,

    #[cfg(test)]
    /// Host structure/vehicle repair residual honesty counters.
    /// Fail-closed: not full DozerAIUpdate percent heal / RepairDockUpdate TimeForFullHeal.
    /// structure: dozer Repair command accepted / structure HP heal ticks applied.
    /// vehicle: SeekingRepair heal ticks at RepairPad / WarFactory / Airfield.
    pub(super) repair_structure_commands: u32,
    #[cfg(test)]
    pub(super) repair_structure_heals: u32,
    #[cfg(test)]
    pub(super) repair_vehicle_heals: u32,

    #[cfg(test)]
    /// Host infantry heal residual honesty counters.
    /// Fail-closed: not full AutoHealBehavior sole-benefactor / vehicle radius matrix.
    /// ambulance: radius AutoHeal infantry HP ticks (AmericaVehicleMedic residual).
    /// heal_pad: HealContain occupant HP ticks.
    pub(super) heal_ambulance_heals: u32,
    /// Authored whole-player AutoHeal module pulse clocks (tech hospital/repair bay).
    pub(crate) whole_player_auto_heal:
        crate::game_logic::host_whole_player_auto_heal::HostWholePlayerAutoHealRegistry,
    #[cfg(test)]
    pub(super) heal_heal_pad_heals: u32,

    #[cfg(test)]
    /// Host China Propaganda / Speaker Tower residual honesty counters.
    /// Fail-closed: not full PropagandaTowerBehavior sole-benefactor / upgrade FX matrix.
    /// heals: radius %max-health heal ticks applied to same-team non-structures.
    /// buffs: ENTHUSIASTIC / SUBLIMINAL weapon-bonus flag grants.
    pub(super) propaganda_heals: u32,
    #[cfg(test)]
    pub(super) propaganda_buffs: u32,
    pub(super) propaganda_scan: crate::game_logic::host_propaganda::HostPropagandaScanState,

    /// Host America Microwave Tank (DISABLED_SUBDUED on structures).
    /// Fail-closed: not full subdual accumulate/heal / laser stream / emitter field.
    pub(super) microwaves: crate::game_logic::host_microwave::HostMicrowaveRegistry,
    /// C++ ParkingPlaceBehavior `m_spaces`: exact per-airfield reservation
    /// records, sized from authored NumRows × NumCols rather than a generic
    /// container roster or retail-name capacity.
    pub(super) airfield_parking_spaces: generals_sim::airfield_parking::AirfieldParking,
    /// C++ ParkingPlaceBehavior runway in-use (airfield → runway slots → jet).
    pub(super) airfield_runways: generals_sim::airfield_runways::AirfieldRunways,
    /// C++ `HeliTakeoffOrLandingState` two-point climb/descent (NeedsRunway=No).
    pub(super) heli_takeoff_or_landing: generals_sim::helipad_motion::HelipadMotions,
    /// C++ ParkingPlaceBehavior ordered healees and pulse deadline.
    pub(super) airfield_healing: generals_sim::airfield_healing::AirfieldHealingRoster,

    /// C++ FlightDeckBehavior runtime stalls / launch-wave / designated orders.
    pub(crate) flight_decks: std::collections::HashMap<
        ObjectId,
        crate::game_logic::host_flight_deck::HostFlightDeckState,
    >,

    /// Host China EMP Pulse (DISABLED_EMP on vehicles/structures).
    /// Fail-closed: not full OCL EMPPulseBomb / EMPPulseEffectSpheroid drawable path.
    pub(super) emp_pulses: crate::game_logic::host_emp_pulse::HostEmpPulseRegistry,
    /// Host BaikonurLaunchPower (door open + detonation multi-blast).
    pub(super) baikonur_launches:
        crate::game_logic::host_baikonur_launch::HostBaikonurLaunchRegistry,
    /// Host DefectorSpecialPower.
    pub(super) defector_special:
        crate::game_logic::host_defector_special_power::HostDefectorSpecialPowerRegistry,
    /// Host CostModifier/Unpause/WeaponBonus upgrade module.
    pub(super) upgrade_module_log:
        crate::game_logic::host_upgrade_module::HostUpgradeModuleLog,
    /// Host ReplaceObject / GrantScience / CommandSet upgrade.
    pub(super) replace_grant_command_upgrades:
        crate::game_logic::host_replace_object_upgrade::HostReplaceGrantCommandUpgradeLog,
    /// Host SubObjectsUpgrade residual log.
    pub(super) sub_objects_upgrades:
        crate::game_logic::host_sub_objects_upgrade::HostSubObjectsUpgradeLog,

    /// Host China Frenzy ("Rage") residual — temporary ally attack buff in radius.
    /// Frenzy_InvisibleMarker + DeletionUpdate residual closed; fail-closed vs FrenzyCloud GPU.
    pub(super) frenzies: crate::game_logic::host_frenzy::HostFrenzyRegistry,

    /// Host USA Strategy Center battle-plan (Bombardment / HoldTheLine / S&D).
    /// Fail-closed: not full BattlePlanUpdate pack/unpack / paralyze / turret matrix.
    pub(super) battle_plans: crate::game_logic::host_strategy_center::HostBattlePlanRegistry,

    /// Host Emergency Repair residual — SingleBurst ally vehicle heal in radius.
    /// Fail-closed: not full OCL RepairVehicles invisible marker / RepairCloud path.
    pub(super) emergency_repairs:
        crate::game_logic::host_emergency_repair::HostEmergencyRepairRegistry,

    /// Host Cleanup Area residual — clear toxin/radiation fields + mines at location.
    /// Fail-closed: not full CleanupHazardUpdate projectile stream / scan loop.
    pub(crate) cleanup_areas: crate::game_logic::host_cleanup_area::HostCleanupAreaRegistry,

    /// Host GLA GPS Scrambler residual — GrantStealth ally vehicles/infantry in radius.
    /// Fail-closed: not full OCL GPSScrambler_InvisibleMarker grow-radius pulse path.
    pub(crate) gps_scramblers: crate::game_logic::host_gps_scrambler::HostGpsScramblerRegistry,

    #[cfg(test)]
    /// Host base-defense residual honesty (Patriot / Gattling auto-fire).
    /// Fail-closed: not full AutoAcquire / WeaponSet / continuous-fire matrix.
    pub(super) base_defense_fires: u32,

    #[cfg(test)]
    /// Host PointDefenseLaser residual honesty (Paladin / Avenger intercept).
    /// Fail-closed: not full PointDefenseLaserUpdate velocity prediction matrix.
    pub(super) point_defense_intercepts: u32,
    #[cfg(test)]
    /// Honesty: ECMTankMissileJammer missiles jammed/scattered residual.
    pub(super) ecm_missiles_jammed: u32,

    #[cfg(test)]
    /// Host Neutron Shell residual honesty (Nuke Cannon secondary blast).
    /// Fail-closed: not full DumbProjectileBehavior / NeutronBlastBehavior modules.
    pub(super) neutron_shell_blasts: u32,

    /// Host Bunker Buster (Stealth Fighter + Upgrade_AmericaBunkerBusters).
    /// DetonationFX on the bunker + CrashThroughBunkerFX while MISSILE_KILLING_SELF.
    /// Fail-closed: not full seismic sim path.
    pub(super) bunker_buster: crate::game_logic::host_bunker_buster::HostBunkerBusterRegistry,

    #[cfg(test)]
    /// Host Comanche Rocket Pods residual honesty (area attack when secondary fires).
    /// ScatterTarget projectile residual closed; tertiary WeaponSet fail-closed.
    pub(super) comanche_rocket_pod_area_attacks: u32,

    #[cfg(test)]
    /// Host Sentry Drone residual honesty (auto-detect spawn + gun auto-fire).
    /// Fail-closed: not full DeployStyleAIUpdate pack/unpack matrix.
    pub(super) sentry_drone_auto_fires: u32,
    #[cfg(test)]
    pub(super) sentry_drone_detects: u32,

    #[cfg(test)]
    /// Host Scout / Hellfire slave-drone residual honesty.
    /// SlavedUpdate follow/guard/2x GuardMaxRange recall is ticked in update_ai.
    pub(super) scout_drone_detects: u32,
    #[cfg(test)]
    pub(super) scout_drone_attaches: u32,
    #[cfg(test)]
    pub(super) hellfire_drone_auto_fires: u32,
    #[cfg(test)]
    pub(super) hellfire_drone_attaches: u32,

    /// Host RadarScan / RadarVanScan FOW temporary-reveal.
    /// RadarVanPing object residual closed; fail-closed vs grid decal GPU path.
    pub(crate) radar_scans: crate::game_logic::host_radar_scan::HostRadarScanRegistry,

    pub(crate) spy_drones: crate::game_logic::host_spy_drone::HostSpyDroneRegistry,
    pub(crate) spy_satellites: crate::game_logic::host_spy_satellite::HostSpySatelliteRegistry,
    /// Draw handles are local to this world and are never transferred by a save.
    #[cfg(feature = "game_client")]
    pub(crate) spy_grid_decals: crate::game_logic::host_spy_satellite::SpyGridRoster,
    /// Host America Countermeasures (aircraft flare diversion).
    /// CountermeasureFlare SpecialObject spawn residual closed.
    pub(crate) countermeasures:
        generals_sim::combat::countermeasures::CountermeasuresRegistry,

    /// Host CIA Intelligence / SpyVision (setUnitsVisionSpied).
    /// Fail-closed: not full SpyVisionUpdate module / kindof filter / sabotage path.
    pub(super) cia_intelligence:
        crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry,

    /// Host hero special-ability (snipe / timed C4 / cash hack).
    /// Fail-closed: not full SpecialAbilityUpdate preparation / flee / upgrade matrix.
    pub(super) hero_abilities: crate::game_logic::host_hero_abilities::HostHeroAbilityRegistry,

    /// Host GLA Black Market residual cash (AutoDepositUpdate residual).
    /// Fail-closed: not full floating text / InitialCaptureBonus / upgrade boost matrix.
    pub(crate) black_markets: crate::game_logic::host_black_market::HostBlackMarketRegistry,

    /// Host Tech Oil Derrick residual cash (AutoDepositUpdate residual).
    /// AutoDeposit residual (SupplyLines boost + floating text host residual closed).
    pub(crate) oil_derricks: crate::game_logic::host_oil_derrick::HostOilDerrickRegistry,

    /// Host China Hacker / Internet Center residual cash (HackInternetAIUpdate).
    /// Fail-closed: not full unpack/pack state machine / variation / floating text.
    pub(crate) hacker_income: crate::game_logic::host_hacker_income::HostHackerIncomeRegistry,

    /// Host America Supply Drop Zone residual cash (OCLUpdate residual).
    /// Fail-closed: not full CreateAtEdge cargo plane / parachute crate fall path
    /// (delayed DeliverPayload spawn residual via host_deliver_payloads).
    pub(crate) supply_drop_zones:
        crate::game_logic::host_supply_drop_zone::HostSupplyDropZoneRegistry,

    /// Host DeliverPayload cargo (delayed payload spawn at location).
    /// Fail-closed: not full AmericaJetCargoPlane Object / DeliverPayloadAIUpdate
    /// flight state machine / parachute container physics (DropDelay stagger +
    /// DropOffset / MaxAttempts / PreOpenDistance constants residual closed).
    pub(super) host_deliver_payloads:
        crate::game_logic::host_deliver_payload::HostDeliverPayloadRegistry,

    /// Host MoneyCrateCollide (unit + BuildingPickup).
    /// Fail-closed: not full CollideModule partition pair / Anim2D MoneyPickUp.
    pub(crate) host_money_crates: crate::game_logic::host_money_crate::HostMoneyCrateRegistry,

    /// Host CommandCenter / RadarVan radar-online (Player::hasRadar).
    /// Fail-closed: not full RadarUpgrade/RadarUpdate grant matrix / power-disable proof.
    pub(crate) host_radar: crate::game_logic::host_radar::HostRadarRegistry,

    /// Host GLA Hijack / ConvertToCarBomb.
    /// Fail-closed: not full HijackerUpdate hide-in-vehicle / WeaponSet chooser matrix.
    pub(super) car_bomb: crate::game_logic::host_car_bomb::HostCarBombRegistry,
    /// Host GLA Saboteur structure sabotage (power/cash/factory/superweapon).
    /// Fail-closed: not full BuildingPickup CrateCollide / EVA floating-text matrix.
    pub(super) saboteur: crate::game_logic::host_saboteur::HostSaboteurRegistry,
    /// USA Pilot recrew residual honesty.
    pub(super) usa_pilot: crate::game_logic::host_usa_pilot::HostUsaPilotRegistry,
    /// GLA Worker / WorkerShoes residual honesty.
    pub(super) gla_worker: crate::game_logic::host_gla_worker::HostGlaWorkerRegistry,

    /// Host GLA Bomb Truck disguise (SpecialAbilityDisguiseAsVehicle).
    /// Fail-closed: not full StealthUpdate transition opacity / model swap matrix.
    pub(super) bomb_truck_disguise:
        crate::game_logic::host_bomb_truck_disguise::HostBombTruckDisguiseRegistry,

    /// Host China Nuclear Tanks (death blast + speed + radiation).
    /// Fail-closed: not full FireWeaponWhenDead exclusive / locomotor visual matrix.
    pub(super) nuclear_tanks: crate::game_logic::host_nuclear_tanks::HostNuclearTanksRegistry,
    /// Host GLA Rebel BoobyTrap (plant + capture/death detonate).
    /// Fail-closed: not full StickyBombUpdate SpecialObject / MaxSpecialObjects matrix.
    pub(super) booby_trap: generals_sim::combat::booby_trap::BoobyTrapRegistry,
    /// Synchronous per-target sticky bomb guard; never serialized as gameplay state.
    pub(super) sticky_bomb_detonations_in_progress: std::collections::HashSet<u32>,

    /// Host China Helix NapalmBomb special ability (blast + FirestormSmall).
    /// Fail-closed: not full SpecialObject NapalmBomb fall / expand animation.
    pub(crate) helix_napalm: crate::game_logic::host_helix_napalm::HostHelixNapalmRegistry,

    /// Host China FireWall / Firestorm (Dragon Tank line of fire zones).
    /// FireWallSegment OCL spawn + InchForwardLocomotor crawl residual closed.
    pub(crate) fire_walls: crate::game_logic::host_firewall::HostFireWallRegistry,

    /// Host China Inferno Cannon residual fire zones (FireFieldSmall DoT).
    /// Fail-closed: not full InfernoTankShell projectile / OCL_FireFieldSmall object spawn.
    pub(crate) inferno_fire_zones:
        crate::game_logic::host_inferno_cannon::HostInfernoFireZoneRegistry,

    /// Host America Aurora dive bomb (delayed FuelAir / AuroraBomb area damage).
    /// FuelAir CreateObjectDie gas SpecialObject residual closed.
    pub(crate) aurora_bombs: crate::game_logic::host_aurora_bomb::HostAuroraBombRegistry,
    #[cfg(test)]
    /// Honesty: AirF/SupW Aurora FuelAir gas objects spawned on dive impact.
    pub(super) aurora_fuel_air_gas_spawned: u32,

    /// Host GLA Angry Mob (nexus damages nearby enemies / expands members).
    /// SpawnBehavior member SpecialObject residual closed.
    pub(crate) angry_mobs: crate::game_logic::host_angry_mob::HostAngryMobRegistry,
    /// C++ MobMemberSlavedUpdate per-module runtime state for this world.
    pub(crate) mob_member_slaved_updates:
        generals_sim::object::mob_member_slaved_update::MobMemberSlavedUpdateRegistry,

    /// Host SCIENCE_StealthFighter production gate residual honesty.
    /// Fail-closed: not full PrerequisiteSciences rank tree / control-bar science UI.
    pub(super) stealth_fighter_science:
        crate::game_logic::host_stealth_fighter::HostStealthFighterRegistry,

    /// Host SCIENCE unit-training (VeterancyGainCreate StartingLevel).
    /// Fail-closed: not full PrerequisiteSciences rank tree / IsTrainable matrix.
    pub(super) unit_training: crate::game_logic::host_unit_training::HostUnitTrainingRegistry,

    /// Synthetic blast and poison state used by residual combat fixtures.
    #[cfg(test)]
    pub(super) scud_poison_zones: crate::game_logic::host_scud_launcher::HostScudPoisonRegistry,
    /// Host Nuke Cannon primary (area + medium radiation).
    pub(super) nuke_cannon_registry: crate::game_logic::host_nuke_cannon::HostNukeCannonRegistry,
    /// Host residual: GLA Toxin Tractor stream/spray/death poison fields.
    pub(super) toxin_tractor: crate::game_logic::host_toxin_tractor::HostToxinTractorRegistry,

    /// Honesty: CleanupStreamProjectile spawned residual.
    pub(super) cleanup_stream_missiles_spawned: u32,
    #[cfg(test)]
    /// Honesty: Angry Mob rock/molotov projectiles spawned residual.
    pub(super) angry_mob_projectiles_spawned: u32,

    #[cfg(test)]
    /// Host Helix PRIMARY minigun residual honesty.
    /// Fail-closed: not full ChinookAIUpdate / COMANCHE_VULCAN Stinger matrix.
    pub(super) helix_minigun_fires: u32,
    #[cfg(test)]
    pub(super) helix_minigun_units_hit: u32,

    #[cfg(test)]
    /// Host residual: USA Battle Drone attach / gun / repair honesty.
    /// ConflictsWith mux is live on queue/giveUpgrade (one drone per vehicle).
    pub(super) battle_drone_attaches: u32,
    #[cfg(test)]
    pub(super) battle_drone_fires: u32,
    #[cfg(test)]
    pub(super) battle_drone_repairs: u32,
    #[cfg(test)]
    pub(super) battle_drone_repair_amount: f32,

    #[cfg(test)]
    /// Host residual: China Tank Hunter RPG + TNT special + horde / nationalism honesty.
    /// Fail-closed: not full SpecialAbilityUpdate flee / MaxSpecialObjects matrix.
    pub(super) tank_hunter_tnt_plants: u32,

    #[cfg(test)]
    /// Host residual: China Hacker DisableBuilding honesty.
    /// Fail-closed: not full unpack/prep/persistent stream matrix.
    pub(super) hacker_disable_building_count: u32,

    #[cfg(test)]
    /// Host residual: USA Missile Defender missile + laser guided special honesty.
    /// Fail-closed: not full SpecialAbilityUpdate prep / LaserBeam object matrix.
    pub(super) missile_defender_laser_specials: u32,
    #[cfg(test)]
    /// Honesty: LaserBeam SpecialObject spawned on MD laser-guided activate.
    pub(super) missile_defender_laser_beams_spawned: u32,

    #[cfg(test)]
    /// Host residual: China Dragon Tank primary flame honesty.
    /// Fail-closed: not full projectile stream / garrison-clear matrix.
    pub(super) dragon_tank_black_napalm_upgrades: u32,

    #[cfg(test)]
    /// Host residual: China Gattling Cannon structure continuous-fire ramp honesty.
    /// Fail-closed: not full CONTINUOUS_FIRE_* model-condition animation matrix.
    pub(super) gattling_building_ground_fires: u32,
    #[cfg(test)]
    pub(super) gattling_building_aa_fires: u32,
    #[cfg(test)]
    pub(super) gattling_building_ramp_mean: u32,
    #[cfg(test)]
    pub(super) gattling_building_ramp_fast: u32,

    #[cfg(test)]
    /// Host residual: USA Patriot ground/AA dual-slot honesty.
    pub(super) patriot_ground_fires: u32,
    #[cfg(test)]
    pub(super) patriot_aa_fires: u32,
    #[cfg(test)]
    /// Honesty: EMPSparks particle systems spawned on EMP victims.
    pub(super) supw_patriot_emp_sparks_spawned: u32,
    #[cfg(test)]
    /// AssistedTargetingUpdate residual: RequestAssistRange requests issued.
    pub(super) patriot_assist_requests: u32,
    #[cfg(test)]
    /// AssistedTargetingUpdate residual: assistants that accepted a request.
    pub(super) patriot_assist_accepts: u32,
    /// Weapon.ini LaserName residual beams (combat fire → presentation freeze).
    pub(super) weapon_lasers: Vec<crate::game_logic::host_weapon_laser::WeaponLaserBeam>,
    #[cfg(test)]
    /// Honesty: Weapon.ini LaserName SpecialObject Things spawned.
    pub(super) weapon_laser_beams_spawned: u32,
    /// C++ ProjectileStreamUpdate residual registry.
    pub(crate) projectile_streams:
        generals_sim::combat::projectile_stream::ProjectileStreamRegistry,
    /// Pending AssistingClipSize residual clips (DelayBetweenShots cadence).
    pub(super) pending_patriot_assists:
        Vec<crate::game_logic::host_base_defense::PendingPatriotAssist>,
    #[cfg(test)]
    /// StealthDetectorUpdate DetectionRate residual scans performed.
    pub(super) stealth_detector_rate_scans: u32,

    /// Sole session stream. The safe local handle is scoped only around
    /// synchronous legacy draw callbacks; cloning it shares this same stream.
    pub(crate) native_hulk_max_lifetime_override: i32,
    pub(crate) logic_random: game_engine::common::random_value::SessionRandom,
    /// Explicitly selected match/replay seed; reset restarts this stream only.
    pub(crate) logic_base_seed: u32,

    /// Game paused state
    pub(super) is_paused: bool,

    /// Time tracking
    pub(super) simulation_clock: generals_sim::time::SimulationClock,
    pub(super) last_fixed_step_diagnostics: FixedStepDiagnostics,

    /// Receiving typed module data and its one plain content name-key namespace.
    /// Startup moves the actual producer here before admitting host templates.
    pub(crate) receiving_module_content:
        Option<game_engine::common::thing::receiving_module_content::ReceivingModuleContent>,
    /// Explicit immutable action catalog for worlds without full Object content.
    /// Production sessions read actions from receiving_module_content.
    pub(crate) command_action_definitions:
        Option<game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions>,
    /// Immutable host projections travel with the originating typed content.
    pub(crate) receiving_object_definitions: Option<crate::assets::ReceivingObjectDefinitions>,

    /// Accepted immutable host definitions restored before each map admission.
    pub(crate) receiving_template_baseline: Option<ReceivingTemplateBaseline>,
    /// True once map-specific receiving overrides have mutated templates/catalogs
    /// away from `receiving_template_baseline`. Allows fresh worlds and maps with
    /// no Map.ini overrides to skip redundant 2,115-template baseline clones.
    pub(crate) receiving_map_overrides_applied: bool,

    /// Thing templates registry
    pub templates: HashMap<String, ThingTemplate>,
    /// Cached build-facility / CommandCenter prerequisite names for AI + script
    /// census (C++ walks factories once; rebuild only when templates mutate).
    /// Template-name -> receiving Draw definitions for FX operations.
    pub(crate) fx_template_drawings_cache:
        std::cell::RefCell<Option<crate::game_logic::FxTemplateDrawings>>,
    /// KindOf bitmask -> Debug KindOf names for the script query snapshot.
    pub(crate) script_kind_names_cache:
        std::cell::RefCell<std::collections::HashMap<u128, std::sync::Arc<Vec<String>>>>,
    /// Frozen template data shared by all draws until a content change.
    pub(crate) known_template_names_cache:
        std::cell::RefCell<Option<crate::presentation_frame::PresentationTemplates>>,
    /// (template count, alias template names where `key != template.name`) for O(1)
    /// `literal_template_exists` negative lookups without scanning all 2,115 templates.
    pub(crate) template_alias_names_cache:
        std::cell::RefCell<Option<(usize, std::collections::HashSet<String>)>>,
    pub(crate) build_facility_template_names_cache: std::cell::RefCell<
        Option<std::sync::Arc<std::collections::HashSet<String>>>,
    >,
    /// Names that already failed host-template + already-loaded Object INI lookup.
    /// Map spawn repeats the same decorative names; do not re-scan archives.
    pub(super) unresolved_spawn_templates: HashSet<String>,

    /// Map data
    pub(super) map_name: String,
    pub(super) map_loaded: bool,
    /// Native application contract; standalone/headless worlds need no Client.
    pub(super) native_drawable_owner_required: bool,
    pub(super) map_loading_phase: super::map_loading::MapLoadingPhase,

    /// Combat system for parallel projectile processing
    pub(crate) combat_system: CombatSystem,
    pub(crate) ownership_events: crate::game_logic::host_owner_log::OwnershipEvents,
    pub(crate) economy_events: crate::game_logic::host_economy_log::EconomyEvents,
    pub(crate) attack_events: crate::game_logic::host_attack_log::AttackEvents,
    pub(crate) production_events: crate::game_logic::host_production_log::ProductionEvents,
    pub(crate) production_spawn_completions:
        Vec<crate::game_logic::host_production_spawn_ready_log::HostProductionSpawnReadyEvent>,

    /// Pathfinding system for parallel path computation
    pub(crate) pathfinding_system: PathfindingSystem,

    /// AI Management System
    pub(crate) ai_manager: AIManager,

    /// Script execution tracking
    pub scripts_loaded: bool,
    pub mission_script_counter: u32,
    /// Diagnostic only. Excluded from simulation decisions and saved state.
    pub(crate) mission_script_failures: u64,

    /// Audio events queued this frame (mirrors C++ TheAudio pattern)
    /// In production, these would be sent to the audio engine
    pub queued_audio_events: crate::game_logic::SessionAudio,
    /// Presentation retry deadlines belong to this world, not ObjectId alone.
    pub(super) ambient_sound_retries: AmbientSoundRetries,

    /// Command queue for UI-generated commands
    pub command_queue: VecDeque<crate::command_system::GameCommand>,
    /// Narrow command-acceptance observation edge used to bind an actual
    /// physical right-click Gather input to the executor-confirmed carriers.
    pub(super) accepted_gather_commands: VecDeque<AcceptedGatherCommand>,
    /// Narrow economy observation edge emitted only by ReturningResources
    /// after crediting carried supplies to a concrete player.
    pub(super) supply_dropoff_events: VecDeque<SupplyDropoffEvent>,
    pub(super) pending_special_abilities: HashMap<ObjectId, PendingSpecialAbility>,

    /// Currently selected objects (used by UI)
    /// Native local drawable selection; replicated player command lists are separate.
    pub selected_objects: Vec<ObjectId>,
    pub(crate) selection_changed_frame: u32,

    pub(in crate::game_logic) partition_manager: PartitionManager,
    pub(super) radar_notifications: RadarNotifications,
    pub(super) last_radar_event: Option<RadarEntry>,
    /// C++ Radar tryUnderAttackEvent throttle (frame, xz pos).
    pub(super) under_attack_event_history: Vec<(u32, f32, f32)>,
    #[cfg(test)]
    /// tryUnderAttackEvent residual honesty fires.
    pub(super) under_attack_events: u32,
    /// EVA BaseUnderAttack residual honesty fires.
    pub(super) eva_base_under_attack: u32,
    /// EVA AllyUnderAttack residual honesty fires.
    pub(super) eva_ally_under_attack: u32,
    /// EVA LowPower residual honesty fires.
    pub(super) eva_low_power: u32,
    /// Next frame LowPower may re-fire (C++ framesBetweenChecks residual).
    pub(super) eva_low_power_next_frame: u32,
    /// Tracks previous low-power state for edge.
    pub(super) eva_low_power_active: bool,
    /// EVA InsufficientFunds residual honesty fires.
    pub(super) eva_insufficient_funds: u32,

    #[cfg(test)]
    /// EVA UpgradeComplete residual honesty fires.
    pub(super) eva_upgrade_complete: u32,
    #[cfg(test)]
    /// EVA GeneralLevelUp residual honesty fires.
    pub(super) eva_general_level_up: u32,
    #[cfg(test)]
    /// EVA SuperweaponReady residual honesty fires.
    pub(super) eva_superweapon_ready: u32,
    #[cfg(test)]
    /// EVA SuperweaponDetected residual honesty fires.
    pub(super) eva_superweapon_detected: u32,
    #[cfg(test)]
    /// EVA SuperweaponLaunched residual honesty fires.
    pub(super) eva_superweapon_launched: u32,
    /// EVA BeaconDetected residual honesty fires.
    pub(super) eva_beacon_detected: u32,
    #[cfg(test)]
    /// EVA hero Own/Enemy *Detected residual honesty fires.
    pub(super) eva_hero_detected: u32,
    #[cfg(test)]
    /// EVA SuperweaponLaunched GPS/Sneak residual honesty fires.
    pub(super) eva_special_launched_misc: u32,
    #[cfg(test)]
    /// RADAR_EVENT_UPGRADE residual honesty fires.
    pub(super) radar_upgrade_events: u32,
    #[cfg(test)]
    /// Structure construction-complete residual honesty fires.
    pub(super) structure_complete_events: u32,
    #[cfg(test)]
    /// Unit production-complete residual honesty fires.
    pub(super) unit_ready_events: u32,
    #[cfg(test)]
    /// RADAR_EVENT_CONSTRUCTION residual honesty fires.
    pub(super) radar_construction_events: u32,
    #[cfg(test)]
    /// Production door cycle residual honesty starts.
    pub(super) production_door_cycles: u32,
    /// C++ BuildAssistant m_sellList.
    pub(super) sell_list: generals_sim::production::StructureSales,
    #[cfg(test)]
    /// Sell residual process starts / finishes.
    pub(super) sell_process_starts: u32,
    #[cfg(test)]
    pub(super) sell_process_finishes: u32,
    #[cfg(test)]
    /// C++ sellObject destroy owned mines.
    pub(super) sell_owned_mines_destroyed: u32,
    #[cfg(test)]
    /// C++ OpenContain::onSelling passenger eject.
    pub(super) sell_passengers_ejected: u32,
    #[cfg(test)]
    /// C++ ParkingPlaceBehavior::killAllParkedUnits.
    pub(super) sell_parked_units_killed: u32,
    #[cfg(test)]
    /// C++ TunnelContain::onSelling last-tunnel eject.
    pub(super) sell_tunnel_last_ejects: u32,
    #[cfg(test)]
    /// C++ ContainModule::onCapture kick residual events.
    pub(super) capture_kick_outs: u32,
    #[cfg(test)]
    /// C++ TunnelContain::onCapture entrance transfer residual events.
    pub(super) capture_tunnel_transfers: u32,
    #[cfg(test)]
    /// C++ TunnelContain last-entrance capture eject residual events.
    pub(super) capture_tunnel_last_ejects: u32,
    #[cfg(test)]
    /// C++ TechBuildingBehavior CAPTURED model residual events.
    pub(super) capture_tech_model_updates: u32,
    #[cfg(test)]
    /// C++ infantry→unmanned vehicle recrew residual events.
    pub(super) unmanned_reclaims: u32,
    #[cfg(test)]
    /// C++ car-bomb dead-man on DISABLED_UNMANNED residual events.
    pub(super) carbomb_unmanned_detonations: u32,
    #[cfg(test)]
    /// C++ OverchargeBehavior exhausted auto-disable residual events.
    pub(super) overcharge_exhaustions: u32,
    #[cfg(test)]
    /// C++ DozerAIUpdate::cancelTask residual events.
    pub(super) dozer_cancel_task_events: u32,
    #[cfg(test)]
    /// C++ MSG_RESUME_CONSTRUCTION residual assigns.
    pub(super) resume_construction_events: u32,
    #[cfg(test)]
    /// C++ DOZER:RepairComplete residual events.
    pub(super) repair_complete_events: u32,
    #[cfg(test)]
    /// C++ DozerPrimaryIdleState bored auto-repair residual events.
    pub(super) dozer_bored_repair_events: u32,
    #[cfg(test)]
    /// C++ DozerPrimaryIdleState bored mine-clear residual events.
    pub(super) dozer_bored_mine_clear_events: u32,
    #[cfg(test)]
    /// C++ RebuildHoleExposeDie spawn residual events.
    pub(super) rebuild_hole_spawns: u32,
    #[cfg(test)]
    /// C++ SupplyWarehouseCreate::onCreate residual registers.
    pub(super) supply_create_warehouse_registers: u32,
    #[cfg(test)]
    /// C++ SupplyCenterCreate::onBuildComplete residual registers.
    pub(super) supply_create_center_registers: u32,
    #[cfg(test)]
    /// C++ GenerateMinefieldBehavior structure mine placements.
    pub(super) structure_minefield_placements: u32,
    /// C++ SpecialPowerCompletionDie + PowerPlantUpdate residual log.
    pub(crate) special_power_completion_log:
        crate::game_logic::host_special_power_completion_die::HostSpecialPowerCompletionLog,
    #[cfg(test)]
    /// C++ StickyBombUpdate follow-position residual ticks.
    pub(crate) sticky_bomb_follow_ticks: u32,
    #[cfg(test)]
    /// C++ StickyBombUpdate target-dead charge destroy.
    pub(crate) sticky_bomb_target_deaths: u32,
    #[cfg(test)]
    /// C++ RebuildHoleBehavior reconstruct residual events.
    pub(super) rebuild_hole_reconstructs: u32,
    #[cfg(test)]
    pub(super) rebuild_hole_workers: u32,
    #[cfg(test)]
    pub(super) rebuild_hole_heals: u32,
    #[cfg(test)]
    pub(super) rebuild_hole_completes: u32,
    #[cfg(test)]
    /// C++ transferAttack residual events around rebuild holes.
    pub(super) rebuild_hole_attack_transfers: u32,
    #[cfg(test)]
    /// C++ RebuildHoleBehavior::transferBombs residual events.
    pub(super) rebuild_hole_bomb_transfers: u32,
    #[cfg(test)]
    /// C++ RECONSTRUCTING death → hole restart residual events.
    pub(super) rebuild_hole_recon_deaths: u32,
    #[cfg(test)]
    /// C++ newWorkerRespawnProcess residual events.
    pub(super) rebuild_hole_worker_restarts: u32,
    pub(super) pending_camera_focus: Option<Vec3>,
    pub(super) visual_speed_multiplier: f32,
    pub(super) script_time_frozen_by_script: bool,
    pub(super) pending_script_fps_limit: Option<i32>,
    pub(super) pending_camera_zoom_reset: bool,
    pub(super) pending_camera_zoom_reset_duration: f32,
    pub(super) pending_camera_zoom_reset_ease_in: f32,
    pub(super) pending_camera_zoom_reset_ease_out: f32,
    pub(super) pending_camera_zoom: Option<CameraZoomRequest>,
    pub(super) pending_camera_pitch: Option<CameraPitchRequest>,
    pub(super) pending_camera_rotate: Option<CameraRotateRequest>,
    pub(super) pending_camera_look_toward: Option<CameraLookTowardWaypointRequest>,
    pub(super) pending_camera_slave_mode_enable: Option<CameraSlaveModeRequest>,
    pub(super) pending_camera_slave_mode_disable: bool,
    pub(super) pending_screen_shakes: Vec<ScreenShakeRequest>,
    pub(super) pending_camera_add_shakers: Vec<CameraAddShakerRequest>,
    pub(super) pending_popup_messages: Vec<ScriptPopupMessageRequest>,
    pub(super) pending_view_guardband: Option<ViewGuardbandRequest>,
    /// Persistent per-world view configuration; no global tactical View owns it.
    pub(super) native_view_guardband: [f32; 2],
    pub(super) pending_camera_bw_mode: Option<CameraBwModeRequest>,
    pub(super) pending_camera_motion_blur: Vec<CameraMotionBlurRequest>,
    pub(super) script_skybox_enabled: bool,
    pub(super) script_cameo_flash_count: HashMap<String, i32>,
    pub(super) script_named_timers: HashMap<String, (String, bool)>,
    pub(super) script_named_timer_display_shown: bool,
    pub(super) script_superweapon_display_enabled: bool,
    pub(super) script_superweapon_hidden_objects: HashSet<ObjectId>,
    /// C++ SuperweaponInfo::m_hiddenByScience latch (InGameUI.cpp:559).
    /// Presence means snapshotted at timer-create; `true` skips SuperweaponReady EVA
    /// and never clears, matching srj InGameUI.cpp:568-570.
    pub(super) eva_superweapon_science_hidden: HashMap<ObjectId, bool>,
    /// Position-only markers from replay events that do not carry an object.
    pub(super) replay_beacons: Vec<Vec3>,
    pub(crate) beacon_client: super::beacon_client_state::BeaconClientState,
    /// Beacon locations created this frame for HUD highlighting/bloom.
    pub(super) recent_beacons: Vec<Vec3>,
    /// Session-owned movable interpreter; execution passes a bounded borrowed
    /// interpreter explicitly to callbacks instead of publishing an active slot.
    pub(in crate::game_logic) session_scripts:
        Option<Box<crate::game_logic::script_execution::SessionScripts>>,
    pub(crate) session_difficulty: Option<crate::ai::AIDifficulty>,
    /// Script input admission belongs to this session; presentation teardown
    /// is delivered separately to the driving interpreter's native service.
    pub(crate) script_input_enabled: bool,
    pub(crate) intro_movie_playing: bool,
    pub(crate) named_script_cache: generals_sim::scripting::named_objects::NamedScriptCache,
    pub(super) script_event_pump_in_flight: Arc<AtomicBool>,
    pub(super) loaded_script_lists: Vec<ScriptList>,
    pub(super) mission_scripts: Arc<MissionScriptHooks>,
    pub(super) script_broadcasts: Vec<ScriptBroadcast>,
    pub(super) new_script_messages: Vec<String>,
    pub(super) cinematic_letterbox: bool,
    pub(super) cinematic_text: Option<(String, f32)>,
    /// C++ FONT_NAME leftover (`Name - Size:N [Bold]`).
    pub(super) cinematic_font: Option<String>,
    pub(super) military_caption: Option<(String, f32)>,
    pub(super) radar_enabled: bool,
    pub(super) radar_forced: bool,
    pub(super) pending_music_stop: bool,
    pub(super) pending_movie: Option<String>,
    pub(super) pending_radar_movie: Option<String>,
    pub(super) mission_objectives: Vec<ObjectiveDisplay>,
    pub(super) objective_lookup: HashMap<String, usize>,
    pub(super) last_map_settings: Option<std::sync::Arc<super::script_loader::InstalledMapSettings>>,
    pub(super) spawned_map_object_ids: Vec<(ObjectId, usize)>,
    /// C++ startNewGame places each slot's starters exactly once; the
    /// receiving spawn pass can run twice per map load, so it records the
    /// players whose starting yard was already attempted.
    pub(super) skirmish_starter_players: std::collections::HashSet<u32>,
    pub(super) terrain: Option<super::terrain::TerrainData>,
    pub(super) runtime_road_segments: Arc<[crate::presentation_frame::PresentationRoadSegment]>,
    pub(super) runtime_terrain_texture_classes: Vec<super::script_loader::BlendTileTextureClass>,
    pub(super) weather_state: RuntimeWeatherState,
    /// C++ `m_sleepyUpdates` host (`GameLogic.cpp:3699-3740`).
    pub(super) recurring_updates: generals_sim::recurring::RecurringUpdates,
    /// Empty storage between frames. A suspended command owns its roster until it resumes.
    pub(super) frame_object_ids: Vec<ObjectId>,
    pub(super) rest_surface: Option<(u64, u64)>,
    /// C++ startNewGame installs MultiplayerScripts.scb when numTeams > 1.
    pub(super) install_multiplayer_scripts: bool,
}
impl GameLogic {
    /// Fixed-step leftover normalized to [0,1]: how far this world is through
    /// the current 30 Hz logic frame. Read by opt-in render interpolation;
    /// callers gate pause/freeze before using it.
    pub(crate) fn logic_interpolation_alpha(&self) -> f32 {
        (self.simulation_clock.carried_seconds() / LOGIC_FRAME_TIMESTEP).clamp(0.0, 1.0)
    }

    /// Asset service bound to this world, not the thread's active service.
    pub(crate) fn application_assets(&self) -> Option<std::sync::Arc<std::sync::Mutex<crate::assets::AssetManager>>> {
        self.application_assets.clone().or_else(|| {
            self.main_services.asset_manager.lock().ok()?.clone()
        })
    }
    /// Give a detached restore candidate access to mounted content while
    /// the current world retains the application's audio binding.
    pub(crate) fn lend_application_assets_for_restore(
        &mut self,
        assets: Arc<std::sync::Mutex<crate::assets::AssetManager>>,
    ) {
        self.application_assets = Some(assets);
    }

    pub(crate) fn bind_application_assets(&mut self, assets: std::sync::Arc<std::sync::Mutex<crate::assets::AssetManager>>) {
        // These assets' authored sounds play in this engine's TheAudio.
        crate::lock_or_recover(&assets)
            .bind_engine_audio(gamelogic::helpers::TheAudio::of(&self.world_services));
        // C++ W3DProjectedShadow.cpp:1638-1649, :1828-1841 & W3DModelDraw.cpp:2825-2839:
        // wire live receiving AssetManager into W3DModelDraw's model-bounds and
        // sub-object name hooks so zero-sized decals/shadows and headlight hiding
        // query real W3D HLOD/mesh prototypes on this world without process globals.
        {
            let bounds_assets = std::sync::Arc::clone(&assets);
            gamelogic::object::draw::register_model_bounds_hook_in(
                &self.world_services,
                Some(std::sync::Arc::new(move |model_name: &str| {
                    let mut manager = bounds_assets.lock().ok()?;
                    let model = manager.load_w3d_model(model_name).ok()?;
                    if let Some(size) = model.constructor_projected_decal_size_xy(model_name, 1.0) {
                        return Some(([0.0, 0.0, 0.0], [size.x * 0.5, size.y * 0.5, 0.0]));
                    }
                    let min = model.bounding_box_min;
                    let max = model.bounding_box_max;
                    if min.is_finite() && max.is_finite() && max.cmpge(min).all() {
                        let center = (min + max) * 0.5;
                        let extent = (max - min) * 0.5;
                        Some((center.to_array(), extent.to_array()))
                    } else {
                        None
                    }
                })),
            );
            let subobj_assets = std::sync::Arc::clone(&assets);
            gamelogic::object::draw::register_sub_object_name_hook_in(
                &self.world_services,
                Some(std::sync::Arc::new(move |model_name: &str| {
                    let Ok(mut manager) = subobj_assets.lock() else {
                        return Vec::new();
                    };
                    let Ok(model) = manager.load_w3d_model(model_name) else {
                        return Vec::new();
                    };
                    let mut names = Vec::new();
                    for hlod in &model.hlods {
                        for lod in &hlod.lods {
                            for child in &lod.subobjects {
                                names.push(child.name.clone());
                            }
                        }
                        if let Some(agg) = &hlod.aggregates {
                            for child in &agg.subobjects {
                                names.push(child.name.clone());
                            }
                        }
                    }
                    names
                })),
            );
        }
        // Existing standalone and Win32 callbacks still use this world's
        // published adapter. Both paths share the same manager.
        *crate::lock_or_recover(&self.main_services.asset_manager) =
            Some(std::sync::Arc::clone(&assets));
        self.application_assets = Some(assets);
    }

    pub(crate) fn rank_points_to_add_at_game_start(&self) -> i32 {
        self.rank_points_to_add_at_game_start
    }

    pub(crate) fn set_rank_points_to_add_at_game_start(&mut self, points: i32) {
        self.rank_points_to_add_at_game_start = points;
    }
    /// Core player roster owned by this match, used by legacy Core callbacks.
    pub fn core_player_roster(&self) -> &std::sync::Arc<std::sync::RwLock<gamelogic::player::PlayerList>> {
        self.world_services.players()
    }
    /// Rank definitions used by this match's Core player callbacks.
    pub fn core_rank_info_store(
        &self,
    ) -> game_engine::common::owned_lock::ProjectedRwLock<
        gamelogic::system::engine_stores::WorldDefStores,
        gamelogic::system::rank_info::RankInfoStore,
    > {
        self.world_services.rank_info_store()
    }

    /// C++ GameLogic::m_rankLevelLimit of this match.
    pub fn rank_level_limit(&self) -> i32 {
        self.rank_level_limit
    }

    /// This world's authored Rank.ini rows (C++ `TheRankInfoStore`), each
    /// granted science named through this world's receiving science catalog.
    pub fn authored_ranks(&self) -> crate::game_logic::AuthoredRanks {
        use crate::game_logic::{AuthoredRank, AuthoredRanks};
        let gameplay = self.world_services.common().ini.gameplay_defs.read();
        let ranks = &gameplay.rank;
        let facts = self.receiving_module_content.as_ref().map(|content| content.science_facts());
        AuthoredRanks::from_rows(
            (1..=ranks.get_rank_level_count())
                .filter_map(|level| ranks.get_rank_info(level))
                .map(|rank| AuthoredRank {
                    skill_points_needed: rank.skill_points_needed,
                    science_purchase_points_granted: rank.science_purchase_points_granted as i32,
                    sciences_granted: rank
                        .sciences_granted
                        .iter()
                        .filter_map(|&science| facts.as_ref().and_then(|facts| facts.name(science)))
                        .map(str::to_owned)
                        .collect(),
                })
                .collect(),
        )
    }

    /// Retail ZH Rank.ini rows (SkillPointsNeeded, SciencePurchasePointsGranted)
    /// admitted into this world, for tests that do not parse Data/INI/Rank.ini.
    #[cfg(test)]
    pub(crate) fn admit_retail_rank_catalog_for_test(&self) {
        use crate::game_logic::host_science_rank::RETAIL_RANK_TABLE;
        let facts = self.receiving_module_content.as_ref().map(|content| content.science_facts());
        let mut gameplay = self.world_services.common().ini.gameplay_defs.write();
        let ranks = &mut gameplay.rank;
        ranks.init();
        for row in &RETAIL_RANK_TABLE {
            let mut rank = game_engine::common::ini::ini_rank::RankInfo::new();
            rank.skill_points_needed = row.skill_points_needed;
            rank.science_purchase_points_granted = row.science_purchase_points_granted as u32;
            // SciencesGranted resolves through the world's admitted Science.ini.
            if let Some(facts) = facts.as_ref() {
                rank.sciences_granted = facts.science(row.science_granted).into_iter().collect();
            }
            ranks.add_rank(rank).unwrap();
        }
    }

    /// C++ GameLogic.h:206-209; changing the cap does not reset player ranks.
    pub fn set_rank_level_limit(&mut self, limit: i32) {
        self.rank_level_limit = limit.max(1);
    }

    /// Freeze a Send-safe W3DModelDraw identity for one admitted object
    /// generation. Mutable playback remains owned by the RenderPipeline.
    pub(crate) fn live_draw_playback_identity(
        &self,
        object: &Object,
    ) -> crate::assets::LiveDrawPlaybackIdentity {
        Self::live_draw_playback_identity_in_world(
            &self.live_draw_playback_world,
            self.visual_world_epoch,
            object,
        )
    }

    pub(in crate::game_logic) fn live_draw_playback_identity_in_world(
        world: &Arc<()>,
        epoch: u64,
        object: &Object,
    ) -> crate::assets::LiveDrawPlaybackIdentity {
        crate::assets::LiveDrawPlaybackIdentity::new(
            Arc::clone(world),
            Arc::clone(&object.visual_draw_identity_token),
            epoch,
            object.id.0,
            object.visual_object_generation,
        )
        .with_native_pose(object.native_pose_revision(), object.get_transform_matrix())
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn matches_live_draw_playback_identity(
        &self,
        object: &Object,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
    ) -> bool {
        identity.matches_birth(
            &self.live_draw_playback_world,
            &object.visual_draw_identity_token,
            self.visual_world_epoch,
            crate::assets::NativeDrawOwnerId::Actor(object.id.0),
            object.visual_object_generation,
        )
    }

    /// Make this world's engine-store bundle the ambient resolution target
    /// (C++ single-world engine: the world being started or committed is THE
    /// world). Idempotent per bundle — a live world resetting itself must
    /// not push a duplicate active-stack entry.

    /// Bind this instance's WorldServices (nested CommonServices), MainServices,
    /// and logic random stream for the duration of `f` only. Nested restore is
    /// stack-based; a peer instance left alive on the same thread cannot observe
    /// these binds after
    /// return. Prefer this over leaving services published until Drop.
    pub fn with_own_services<R>(&self, f: impl FnOnce() -> R) -> R {
        let world = std::sync::Arc::clone(&self.world_services);
        let main = std::sync::Arc::clone(&self.main_services);
        let logic_random = self.logic_random.clone();
        crate::main_services::with_main_services(&main, || {
            gamelogic::system::engine_stores::with_world_services(&world, || {
                game_engine::common::random_value::with_session_random(&logic_random, f)
            })
        })
    }

    /// Mutable variant of [`Self::with_own_services`].
    pub(crate) fn with_own_services_mut<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let world = std::sync::Arc::clone(&self.world_services);
        let main = std::sync::Arc::clone(&self.main_services);
        let logic_random = self.logic_random.clone();
        crate::main_services::with_main_services(&main, || {
            gamelogic::system::engine_stores::with_world_services(&world, || {
                game_engine::common::random_value::with_session_random(&logic_random, || f(self))
            })
        })
    }

    #[cfg(test)]
    pub(crate) fn install_as_active_stores(&self) {
        // Transitional: publishes World + Main for nested free-function bridges
        // (active_services, localization, destroy log, …). Prefer with_own_services
        // for call-scoped publish; this leaves the bags bound until Drop/uninstall.
        let bundle = Arc::clone(&self.world_services);
        if !gamelogic::system::engine_stores::is_services_active(&bundle) {
            gamelogic::system::engine_stores::install_services(bundle);
        }
        let main = Arc::clone(&self.main_services);
        let already_main = crate::main_services::try_main_services()
            .is_some_and(|active| Arc::ptr_eq(&active, &main));
        if !already_main {
            crate::main_services::install_main_services(main);
        }
    }
}

impl Drop for GameLogic {
    fn drop(&mut self) {
        // Logical owner teardown clears this exact grid, including literal
        // direct-delete residuals. Drop never needs an Object operation loan.
        crate::lock_or_recover(self.world_services.shroud())
            .clear_host_scalar_grid();
        // C++ TheUpgradeCenter/TheAI live and die with the owning world.
        // Pop this world's bundle only while it still heads the active
        // stack; the bundle it displaced is reinstated, and a world that
        // died while a newer one was live only drops its buried entry so no
        // later pop can reinstate it.
        gamelogic::system::engine_stores::uninstall_services(&self.world_services);
        crate::main_services::uninstall_main_services_if_current(&self.main_services);
    }
}

/// Ownership: the per-world weather state, its normalization rules, the
/// WorldInfo application logic, and the save/load serde shape live in
/// `generals_sim::weather`. This re-export keeps the legacy
/// `game_logic::game_logic::RuntimeWeatherState` path working unchanged.
pub use generals_sim::weather::RuntimeWeatherState;

impl GameLogic {
    pub(crate) fn set_script_input_enabled(&mut self, enabled: bool) {
        self.script_input_enabled = enabled;
    }

    pub(crate) fn script_input_enabled(&self) -> bool {
        self.script_input_enabled
    }
}

impl GameLogic {
    /// Rebind runtime-only projectile identities after restoring the object arena.
    pub(crate) fn rebind_projectile_actor_births(&mut self) {
        let epoch = self.visual_world_epoch;
        let objects = &self.objects;
        for projectile in self.combat_system.projectiles_mut() {
            if projectile.owns_receiving_actor() {
                let object = objects.get(&projectile.id)
                    .expect("validated projectile snapshot requires its world Object");
                projectile.projectile_actor_birth = Some((object.visual_object_generation, epoch));
            }
        }
    }

    pub(crate) fn validate_projectile_actor_births(&self) -> Result<(), String> {
        for projectile in self.combat_system.projectiles_snapshot() {
            if projectile.owns_receiving_actor() {
                let birth = self.objects.get(&projectile.id)
                    .map(|object| (object.visual_object_generation, self.visual_world_epoch));
                if birth.is_none() || birth != projectile.projectile_actor_birth {
                    return Err(format!("projectile {:?} does not own its world Object birth", projectile.id));
                }
            }
        }
        Ok(())
    }
}

impl GameLogic {
    /// C++ GameLogicDispatch.cpp:1762-1787 (MSG_SELF_DESTRUCT): walk players in
    /// slot-index order and pick the first mutual ally for whom
    /// `TheVictoryConditions->hasSinglePlayerBeenDefeated(otherPlayer)` is false.
    pub(crate) fn living_mutual_ally_in_slot_order(&self, player_id: u32) -> Option<u32> {
        use game_engine::common::game_common::Relationship;
        let mut ids: Vec<u32> = self.players.keys().copied().collect();
        ids.sort_unstable();
        for other in ids {
            if other == player_id {
                continue;
            }
            let Some(other_player) = self.players.get(&other) else {
                continue;
            };
            if self.player_relationship(player_id, other) == Relationship::Allies
                && self.player_relationship(other, player_id) == Relationship::Allies
            {
                if crate::game_logic::victory_conditions::host_has_single_player_been_defeated(
                    &self.victory_conditions,
                    other_player,
                    &self.players,
                    self.objects.read(),
                    self.player_template_definitions.as_ref(),
                ) {
                    continue;
                }
                return Some(other);
            }
        }
        None
    }

    pub(crate) fn receiving_template_baseline_map(&self) -> Option<&HashMap<String, ThingTemplate>> {
        match self.receiving_template_baseline.as_ref()? {
            ReceivingTemplateBaseline::MatchesLive => Some(&self.templates),
            ReceivingTemplateBaseline::Snapshot(arc) => Some(arc.as_ref()),
        }
    }

    pub(crate) fn receiving_template_baseline_snapshot(&self) -> Option<ReceivingTemplateBaseline> {
        match self.receiving_template_baseline.as_ref()? {
            ReceivingTemplateBaseline::MatchesLive => Some(ReceivingTemplateBaseline::Snapshot(
                std::sync::Arc::new(self.templates.clone()),
            )),
            ReceivingTemplateBaseline::Snapshot(arc) => Some(ReceivingTemplateBaseline::Snapshot(
                std::sync::Arc::clone(arc),
            )),
        }
    }
}
