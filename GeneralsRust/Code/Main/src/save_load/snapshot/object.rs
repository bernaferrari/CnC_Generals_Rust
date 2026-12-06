//! Typed records for object snapshots.

use super::{DozerTaskObjectSnapshot, object_lifecycle::ObjectLifecycleSnapshot};
use crate::game_logic::{
    AIState, Experience, GeometryInfo, HackerDisableChannelState, Health, Movement, ObjectId,
    SupplyTruckState, Team, Weapon, WeaponFireStatus, WeaponLockType,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Persisted mutable cursor for one concrete PRIMARY/SECONDARY/TERTIARY
/// WeaponSet slot.
///
/// Authored `ShotsPerBarrel`, validated draw barrel count, and the active
/// weapon-source cache deliberately stay runtime data. They are rebuilt from
/// the restored Thing/WeaponSet before these two cursor values are staged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponBarrelStateSnapshot {
    #[serde(default)]
    pub current_barrel: u8,
    #[serde(default = "default_weapon_barrel_shots_left")]
    pub shots_left_on_barrel: u32,
}

/// Mutable economy/collector ownership state appended at schema v5.  It is a
/// separate object tail so v1-v4 object records preserve their exact layout.
/// Physical counts belong to the actor record; generic stored supplies retain their own units.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorRuntimeSnapshot {
    pub owner_player_id: Option<u32>,
    pub preferred_dock_id: Option<ObjectId>,
    pub target: Option<ObjectId>,
    pub supply_center_spawn_behavior_fired: bool,
    pub supply_truck_state: SupplyTruckState,
    pub supply_truck_force_pending: bool,
    pub supply_truck_next_dock_action_frame: u32,
    pub warehouse_boxes: i32,
    pub stored_supply_boxes: i32,
    pub generic_stored_supplies: u32,
}

pub const fn default_weapon_barrel_shots_left() -> u32 {
    // A missing v1-v3/v4-default cursor is not an authored one-shot weapon.
    // `Object::restore_weapon_barrel_runtime_for_slot` normalizes this zero to
    // the restored Weapon.ini `ShotsPerBarrel`, preserving a fresh legacy
    // cursor instead of silently forcing every old weapon to one shot.
    0
}

impl Default for WeaponBarrelStateSnapshot {
    fn default() -> Self {
        Self {
            current_barrel: 0,
            shots_left_on_barrel: default_weapon_barrel_shots_left(),
        }
    }
}

pub(crate) fn default_weapon_barrel_state_snapshots() -> [WeaponBarrelStateSnapshot; 3] {
    [WeaponBarrelStateSnapshot::default(); 3]
}

/// Complete object state snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectSnapshot {
    pub id: ObjectId,
    pub template_name: String,
    pub team: Team,
    pub player_id: u32,
    /// C++ Object::m_producerID, retained even after the producer is destroyed.
    pub producer_id: Option<ObjectId>,

    // Physical state
    pub geometry: GeometryInfo,
    pub status: ObjectStatusSnapshot,
    pub lifecycle: Box<ObjectLifecycleSnapshot>,
    pub spawn_behavior: Option<Box<super::SpawnBehaviorSnapshot>>,
    pub health: Health,
    pub movement: Movement,

    // Gameplay state
    pub experience: Experience,
    pub weapons: Vec<Weapon>,
    pub contained_objects: Vec<ObjectId>,
    pub container_object: Option<ObjectId>,

    // Module states
    /// Keyed by explicit module name; ordered so archives encode
    /// deterministically (a `HashMap` would leak random iteration to wire).
    pub modules: BTreeMap<String, ModuleSnapshot>,

    // Special object-specific data
    pub object_type: ObjectTypeSnapshot,

    /// Live C++ `SpecialAbilityUpdate` state for a parsed Hacker Disable
    /// Building channel.  This is deliberately trailing: bincode snapshots
    /// written before the channel have a distinct predecessor mirror, while
    /// the current schema preserves a source/target channel across save/load.
    #[serde(default)]
    pub hacker_disable_channel: Option<HackerDisableChannelState>,

    /// v4 logical mutable barrel cursors for the three concrete WeaponSet
    /// slots. This is an ObjectSnapshot tail rather than a nested `Weapon`
    /// change, so historical mirrors retain their exact Weapon layout.
    #[serde(default = "default_weapon_barrel_state_snapshots")]
    pub weapon_barrel_states: [WeaponBarrelStateSnapshot; 3],

    /// Last normalized accepted-discharge marker. A zero sequence is the
    /// sole unseen sentinel; slot/barrel/frame are meaningful only then.
    #[serde(default)]
    pub last_weapon_discharge_sequence: u64,
    #[serde(default)]
    pub last_weapon_discharge_slot: u8,
    #[serde(default)]
    pub last_weapon_discharge_barrel: u8,
    #[serde(default)]
    pub last_weapon_discharge_frame: u32,

    /// v5 collector/ownership tail. Older saves leave this absent and retain
    /// their historic fail-closed fresh collector state.
    #[serde(default)]
    pub collector_runtime: Option<CollectorRuntimeSnapshot>,

    /// v7 parallel Weapon tail for C++ `Weapon::m_suspendFXFrame`.  Keeping
    /// this outside the nested `Weapon` record preserves every v1-v6
    /// positional layout.  Entries are aligned with `weapons`; missing or
    /// malformed entries restore as the fail-closed zero sentinel.
    #[serde(default)]
    pub weapon_suspend_fx_frames: Vec<u32>,

    /// v8 source-keyed C++ FireWeaponWhenDamaged/Dead behavior runtime.
    /// This tail is deliberately separate from ordinary WeaponSet slots:
    /// every damaged role owns an independent PRIMARY Weapon allocation.
    #[serde(default)]
    pub temporary_weapon_runtime:
        Option<generals_sim::weapon::temporary::TemporaryWeaponRuntimeBundle>,

    /// C++ `TempWeaponBonusHelper::xfer` (`TempWeaponBonusHelper.cpp:112-113`)
    /// persists `m_currentBonus` + `m_frameToRemove`. Host Frenzy is the
    /// live residual of that helper: active flag, 1..=3 tier, expiry frame.
    /// Trailing + `serde(default)` so current v12 bincode records still
    /// decode when the tail is absent.
    #[serde(default)]
    pub weapon_bonus_frenzy: bool,
    #[serde(default)]
    pub weapon_bonus_frenzy_level: u8,
    #[serde(default)]
    pub weapon_bonus_frenzy_until_frame: u32,

    /// Versioned world-record tail: embedded Weapon serde layout stays unchanged.
    /// Concrete slot order preserves inactive slots and absolute frame deadlines.
    #[serde(default)]
    pub weapon_frame_clocks: [(u32, bool, u32); 3],
    /// Retained target-condition edge for owned weapon bonus callbacks.
    #[serde(default)]
    pub weapon_bonus_target_faerie_fire: bool,
    /// Explicit applied garrison bonus, independent of containment references.
    #[serde(default)]
    pub weapon_bonus_garrisoned: bool,
    /// Concrete shared-slot status cannot be reconstructed from empty ammo.
    #[serde(default)]
    pub weapon_frame_statuses: [WeaponFireStatus; 3],

    /// CountermeasuresBehavior timers, magazine, and live flare identities.
    pub aircraft_countermeasures: Option<generals_sim::combat::countermeasures::AircraftCountermeasures>,
    /// Pickup continuation for a crate registered with the simulation.
    pub money_crate: Option<generals_sim::money_crate::HostMoneyCrateEntry>,
    pub production_door: Option<ProductionDoorContinuation>,
    pub stealth_detector: Option<StealthDetectorContinuation>,
    /// PointDefenseLaserUpdate continuations in authored module order.
    pub point_defense: Vec<generals_sim::combat::point_defense::PointDefenseState>,
    /// LifetimeUpdate deadline for an admitted laser beam.
    pub laser_beam: Option<generals_sim::combat::laser_beam::LaserBeamLifetime>,
    /// Scripted transport movement and pending unload on this Object.
    pub transport_movement: Option<super::TransportMovementSnapshot>,
}

/// Mutable ProductionUpdate door phases and construction model condition deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductionDoorContinuation {
    pub doors: generals_sim::production::ProductionDoorState,
    pub construction_complete_clear_frame: u32,
}

/// Mutable StealthDetectorUpdate settings and its next scan deadline.
/// The receiving detector keeps its authored KindOf filters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StealthDetectorContinuation {
    pub enabled: bool,
    pub range: f32,
    pub rate_frames: u32,
    pub next_scan_frame: u32,
}

impl ObjectSnapshot {
    pub(super) fn validate_module_continuations(&self) -> crate::save_load::SaveLoadResult<()> {
        use crate::save_load::SaveLoadError;
        if self.point_defense.iter().any(|module| module.target == Some(ObjectId(0))) {
            return Err(SaveLoadError::Corrupted(format!(
                "invalid point-defense target for object {}",
                self.id.0
            )));
        }
        if let Some(saved) = self.production_door {
            if usize::from(saved.doors.active_index) >= saved.doors.phases.len() {
                return Err(SaveLoadError::Corrupted("invalid production-door active index".into()));
            }
            if saved.doors.phases.iter().any(|phase| !matches!(phase, 0 | 1 | 2 | 4)) {
                return Err(SaveLoadError::Corrupted("invalid production-door phase".into()));
            }
        }
        if let Some(saved) = self.stealth_detector {
            if !saved.range.is_finite() || saved.range < 0.0 {
                return Err(SaveLoadError::Corrupted("invalid stealth-detector range".into()));
            }
        }
        Ok(())
    }
}

/// Object status snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectStatusSnapshot {
    pub ai_state: AIState,
    pub destroyed: bool,
    pub under_construction: bool,
    pub selected: bool,
    pub moving: bool,
    pub attacking: bool,
    pub airborne_target: bool,
    pub stealthed: bool,
    /// C++ OBJECT_STATUS_DETECTED residual. Serde default for older snapshots.
    #[serde(default)]
    pub detected: bool,
    pub garrisoned: bool,
    pub being_repaired: bool,
    pub on_fire: bool,
    pub poisoned: bool,
    pub radar_jammed: bool,
    pub disabled_underpowered: bool,
    pub disabled_underpowered_until_frame: u32,
    pub disabled_default: bool,
    pub disabled_freefall: bool,
    pub disabled_awestruck: bool,
    pub disabled_awestruck_until_frame: u32,
    pub disabled_brainwashed: bool,
    pub disabled_brainwashed_until_frame: u32,
    /// C++ DISABLED_UNMANNED residual (Jarmen Kell kill-pilot). Serde default for older snaps.
    #[serde(default)]
    pub disabled_unmanned: bool,
    /// C++ DISABLED_HACKED residual (Black Lotus DisableVehicleHack). Serde default for older snaps.
    #[serde(default)]
    pub disabled_hacked: bool,
    /// Absolute host logic frame when DISABLED_HACKED expires (0 = inactive).
    #[serde(default)]
    pub disabled_hacked_until_frame: u32,
    /// C++ DISABLED_EMP residual (EMPUpdate / SuperweaponEMPPulse). Serde default for older snaps.
    #[serde(default)]
    pub disabled_emp: bool,
    /// Absolute host logic frame when DISABLED_EMP expires (0 = inactive).
    #[serde(default)]
    pub disabled_emp_until_frame: u32,
    /// Host ECM tank / jammer residual: weapons cannot fire in jam radius.
    /// Serde default for older snaps.
    #[serde(default)]
    pub weapons_jammed: bool,
    /// C++ DISABLED_SUBDUED residual (Microwave structure cook). Serde default for older snaps.
    #[serde(default)]
    pub disabled_subdued: bool,
    /// C++ OBJECT_STATUS_IS_CARBOMB residual. Serde default for older snaps.
    #[serde(default)]
    pub is_carbomb: bool,
    /// C++ OBJECT_STATUS_HIJACKED residual. Serde default for older snaps.
    #[serde(default)]
    pub hijacked: bool,
    /// Active concrete WeaponSet slot (`0` primary, `1` secondary, `2` tertiary).
    #[serde(default)]
    pub active_weapon_slot: u8,
    /// C++ WeaponSet lock mode.  Defaults for save files created before lock
    /// state was persisted.
    #[serde(default)]
    pub weapon_lock_type: WeaponLockType,
    /// Concrete slot guarded by `weapon_lock_type`.
    #[serde(default)]
    pub weapon_lock_slot: u8,
    /// Wave 79 Drawable residual: CamoNetting / Camouflage `StealthLookType` ordinal
    /// (`Object::camo_stealth_look` / C++ `Drawable::m_stealthLook`).
    /// Serde default for older snapshots.
    #[serde(default)]
    pub camo_stealth_look: u8,
    /// C++ StealthUpdate::m_detectionExpiresFrame (`StealthUpdate.cpp:1130`).
    /// Absolute host logic frame when OBJECT_STATUS_DETECTED expires (0 = no timer).
    /// Serde default for older snapshots — missing field must not leave DETECTED stuck.
    #[serde(default)]
    pub detection_expires_frame: u32,
    /// C++ StealthUpdate::m_stealthAllowedFrame (`StealthUpdate.cpp:1127`).
    /// Absolute host logic frame when the unit may re-cloak after a reveal.
    #[serde(default)]
    pub stealth_allowed_frame: u32,
    /// C++ OBJECT_STATUS_UNSELECTABLE (`Object.cpp` named m_status bits).
    #[serde(default)]
    pub unselectable: bool,
    /// C++ OBJECT_STATUS_DEPLOYED (DeployStyle pack/unpack).
    #[serde(default)]
    pub deployed: bool,
    /// Propagated disable mask and its deadline, independent of the script bit.
    pub disabled_script_disabled: bool,
    pub disabled_script_disabled_until_frame: u32,
    pub script_status_disabled: bool,
    pub disabled_script_underpowered: bool,
    pub disabled_script_underpowered_until_frame: u32,
    pub script_status_underpowered: bool,
    /// C++ OBJECT_STATUS_SCRIPT_UNSELLABLE (`ObjectScriptStatusBits.h`).
    #[serde(default)]
    pub script_unsellable: bool,
    /// C++ OBJECT_STATUS_SCRIPT_UNSTEALTHED (`ObjectScriptStatusBits.h`).
    #[serde(default)]
    pub script_unstealthed: bool,
    /// C++ DISABLED_PARALYZED residual (BattlePlanChangeParalyzeTime).
    #[serde(default)]
    pub disabled_paralyzed: bool,
    /// Absolute host logic frame when DISABLED_PARALYZED expires (0 = inactive).
    #[serde(default)]
    pub disabled_paralyzed_until_frame: u32,
    /// C++ SpyVisionUpdate::m_disabledUntilFrame (Internet Center sabotage).
    #[serde(default)]
    pub spy_vision_disabled_until_frame: u32,
    /// C++ SpyVisionUpdate::m_resetTimersNextUpdate.
    #[serde(default)]
    pub spy_vision_reset_timers: bool,
    /// C++ SpyVisionUpdate self-powered Hack II next wake (`m_deactivateFrame` + interval).
    #[serde(default)]
    pub spy_vision_hack_two_wake_frame: u32,
    /// C++ OBJECT_STATUS_PARACHUTING residual.
    #[serde(default)]
    pub parachuting: bool,
    /// AmericaParachute OpenClose residual (`ParachuteContain::m_opened`).
    #[serde(default)]
    pub parachute_open: bool,
    /// C++ ParachuteContain::m_startZ (OpenDist freefall origin).
    #[serde(default)]
    pub parachute_start_height: f32,
    /// C++ ParachuteContain `m_pitch` / `m_roll` / rates while chute open.
    #[serde(default)]
    pub parachute_pitch: f32,
    #[serde(default)]
    pub parachute_roll: f32,
    #[serde(default)]
    pub parachute_pitch_rate: f32,
    #[serde(default)]
    pub parachute_roll_rate: f32,
    /// C++ ParachuteContain::m_landingOverride.
    #[serde(default)]
    pub parachute_landing_override: Option<Vec3>,
    /// C++ ParachuteContain::m_isLandingOverrideSet.
    #[serde(default)]
    pub parachute_landing_override_set: bool,
    /// C++ OBJECT_STATUS_FAERIE_FIRE residual (Avenger paint).
    #[serde(default)]
    pub faerie_fire: bool,
    /// C++ StatusDamageHelper::m_frameToHeal (absolute expiry frame).
    #[serde(default)]
    pub faerie_fire_until_frame: u32,
    /// C++ DISABLED_HELD (`Object.cpp:4150` disabled mask). Script NAMED_SET_HELD.
    #[serde(default)]
    pub disabled_held: bool,
    pub disabled_held_until_frame: u32,
}

impl Default for ObjectStatusSnapshot {
    fn default() -> Self {
        Self {
            ai_state: AIState::Idle,
            destroyed: false,
            under_construction: false,
            selected: false,
            moving: false,
            attacking: false,
            airborne_target: false,
            stealthed: false,
            detected: false,
            garrisoned: false,
            being_repaired: false,
            on_fire: false,
            poisoned: false,
            radar_jammed: false,
            disabled_underpowered: false,
            disabled_underpowered_until_frame: 0,
            disabled_default: false,
            disabled_freefall: false,
            disabled_awestruck: false,
            disabled_awestruck_until_frame: 0,
            disabled_brainwashed: false,
            disabled_brainwashed_until_frame: 0,
            disabled_unmanned: false,
            disabled_hacked: false,
            disabled_hacked_until_frame: 0,
            disabled_emp: false,
            disabled_emp_until_frame: 0,
            weapons_jammed: false,
            disabled_subdued: false,
            is_carbomb: false,
            hijacked: false,
            active_weapon_slot: 0,
            weapon_lock_type: WeaponLockType::NotLocked,
            weapon_lock_slot: 0,
            camo_stealth_look: 0,
            detection_expires_frame: 0,
            stealth_allowed_frame: 0,
            unselectable: false,
            deployed: false,
            disabled_script_disabled: false,
            disabled_script_disabled_until_frame: 0,
            script_status_disabled: false,
            disabled_script_underpowered: false,
            disabled_script_underpowered_until_frame: 0,
            script_status_underpowered: false,
            script_unsellable: false,
            script_unstealthed: false,
            disabled_paralyzed: false,
            disabled_paralyzed_until_frame: 0,
            spy_vision_disabled_until_frame: 0,
            spy_vision_reset_timers: false,
            spy_vision_hack_two_wake_frame: 0,
            parachuting: false,
            parachute_open: false,
            parachute_start_height: 0.0,
            parachute_pitch: 0.0,
            parachute_roll: 0.0,
            parachute_pitch_rate: 0.0,
            parachute_roll_rate: 0.0,
            parachute_landing_override: None,
            parachute_landing_override_set: false,
            faerie_fire: false,
            faerie_fire_until_frame: 0,
            disabled_held: false,
            disabled_held_until_frame: 0,
        }
    }
}

/// Module state snapshot (generic module data)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ModuleSnapshot {
    Panic(crate::game_logic::object::PanicSaveState),
    Production(ProductionModuleSnapshot),
    Weapon(WeaponModuleSnapshot),
    Body(BodyModuleSnapshot),
    Locomotor(LocomotorModuleSnapshot),
    Physics(PhysicsModuleSnapshot),
    Contain(ContainModuleSnapshot),
    Upgrade(UpgradeModuleSnapshot),
    DozerTasks(DozerTaskObjectSnapshot),
    BaseAi(super::base_ai_machine_persist::BaseAiObjectSnapshot),
    /// Current host projection; C++ keeps this independently per Weapon.
    ActiveWeaponStatus(WeaponFireStatus),
    /// C++ OpenContain::m_playerEnteredMask, represented by its one player ID.
    OpenContainEntered(u32),
    /// C++ OpenContain::m_doorCloseCountdown in logic frames.
    OpenContainDoor(u32),
    /// CaveContain's per-object state; original Team identity uses the
    /// existing validated original-Team snapshot capsule.
    CaveContain {
        needs_build_complete: bool,
        cave_index: i32,
    },
    QueueExit(crate::game_logic::buildings::ProductionExitRuntimeState),
    /// Authoritative Object transform, in column-major order. Older records
    /// without this capsule retain their historical position/yaw restore.
    ObjectTransform([f32; 16]),
    /// AIFollowPathState::m_index into this Object's ReceivingBaseAI goal path.
    FollowPath(u32),
    ActiveDozerTask(super::dozer_task_module::ActiveDozerTaskSnapshot),
}

/// Production module snapshot  
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductionModuleSnapshot {
    pub production_queue: Vec<ProductionQueueEntry>,
    pub is_producing: bool,
    pub production_progress: f32,
    pub rally_point: Option<glam::Vec3>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductionQueueEntry {
    pub template_name: String,
    pub progress: f32,
    pub cost: u32,
    /// C++ `ProductionEntry::m_framesUnderConstruction`.
    pub construction_frames: u32,
    /// C++ ProductionEntry quantity state.  It must survive with Queue exit
    /// delay so a save after the first member of a modifier batch does not
    /// recreate or discard remaining members on load.
    #[serde(default = "production_quantity_one")]
    pub quantity_total: u32,
    #[serde(default)]
    pub quantity_produced: u32,
    /// `false` is C++ PRODUCTION_UNIT, preserving legacy snapshot behavior.
    #[serde(default)]
    pub is_upgrade: bool,
}

fn production_quantity_one() -> u32 {
    1
}

/// Weapon module snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeaponModuleSnapshot {
    pub weapons: Vec<Weapon>,
    pub current_target: Option<ObjectId>,
    pub firing_state: FiringState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FiringState {
    Idle,
    Acquiring,
    Firing,
    Reloading,
}

/// Body module snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodyModuleSnapshot {
    pub body_type: String,
    pub max_health: f32,
    pub armor_type: String,
    pub damage_states: Vec<DamageState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DamageState {
    pub threshold: f32,
    pub effects_active: Vec<String>,
}

/// Locomotor module snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocomotorModuleSnapshot {
    pub locomotor_type: String,
    pub movement_state: MovementState,
    pub path: Vec<glam::Vec3>,
    pub path_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MovementState {
    Idle,
    Moving,
    Turning,
    Blocked,
}

/// Physics module snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsModuleSnapshot {
    pub velocity: glam::Vec3,
    pub angular_velocity: f32,
    pub forces: Vec<Force>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Force {
    pub direction: glam::Vec3,
    pub magnitude: f32,
    pub duration: f32,
}

/// Contain module snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainModuleSnapshot {
    pub max_capacity: usize,
    pub contain_type: String,
}

/// Upgrade module snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpgradeModuleSnapshot {
    pub active_upgrades: Vec<String>,
    pub upgrade_progress: BTreeMap<String, f32>,
}

/// Object type specific data
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ObjectTypeSnapshot {
    Unit(UnitSnapshot),
    Building(BuildingSnapshot),
    Projectile(ProjectileSnapshot),
    Resource(ResourceSnapshot),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitSnapshot {
    pub unit_type: String,
    pub formation_position: Option<glam::Vec3>,
    pub formation_id: Option<u32>,
    pub group_id: Option<u32>,
    pub waypoints: Vec<glam::Vec3>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildingSnapshot {
    pub building_type: String,
    pub construction_progress: f32,
    pub power_provided: i32,
    pub power_required: i32,
    pub is_powered: bool,
    pub connected_buildings: Vec<ObjectId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectileSnapshot {
    pub projectile_type: String,
    pub source_object: ObjectId,
    pub target_object: Option<ObjectId>,
    pub target_position: glam::Vec3,
    pub flight_time: f32,
    pub max_flight_time: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceSnapshot {
    pub resource_type: String,
    pub amount: u32,
    pub depletion_rate: f32,
    pub is_infinite: bool,
}

impl Default for CollectorRuntimeSnapshot {
    fn default() -> Self {
        Self {
            owner_player_id: None,
            preferred_dock_id: None,
            target: None,
            supply_center_spawn_behavior_fired: false,
            supply_truck_state: SupplyTruckState::Idle,
            supply_truck_force_pending: false,
            supply_truck_next_dock_action_frame: 0,
            warehouse_boxes: 0,
            stored_supply_boxes: 0,
            generic_stored_supplies: 0,
        }
    }
}

impl ObjectSnapshot {
    pub(super) fn validate_geometry_and_layer(&self) -> crate::save_load::SaveLoadResult<()> {
        if self
            .lifecycle
            .current_layer
            .is_some_and(|layer| layer > generals_sim::pathfinding::LAYER_LAST)
        {
            return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                "Object current layer for {} is invalid",
                self.id
            )));
        }
        if let Some(shape) = self.lifecycle.geometry_shape
            && [shape.height, shape.major_radius, shape.minor_radius]
                .into_iter()
                .any(|value| !value.is_finite() || value < 0.0)
        {
            return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                "mutable geometry continuation for {}: invalid shape extent",
                self.id
            )));
        }
        Ok(())
    }

    pub(super) fn validate_receiving_body(
        &self,
        world: &crate::game_logic::GameLogic,
    ) -> crate::save_load::SaveLoadResult<()> {
        let Some(kind) = self.lifecycle.body_kind else {
            return Ok(());
        };
        let template = super::receiving_template::resolve(world, &self.template_name)?;
        if let Some(template) = template.as_deref() {
            if let Some(error) = &template.body_definition_error {
                return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                    "body-kind continuation: receiving Body definition invalid: {error}"
                )));
            }
            if template.body_kind.is_some_and(|loaded| loaded != kind) {
                return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                    "body-kind continuation: Body class differs from saved module for {}",
                    self.template_name
                )));
            }
        }
        Ok(())
    }
}
