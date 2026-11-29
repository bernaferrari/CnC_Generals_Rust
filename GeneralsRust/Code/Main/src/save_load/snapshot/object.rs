//! Object snapshot types and Xfer residual.

use super::xfer_helpers::{xfer_btreemap_default, xfer_option, xfer_vec_default, xfer_vec_vec3};
use super::*;
use crate::game_logic::*;
use crate::save_load::{SaveLoadError, SaveLoadResult, Xfer, XferData, XferMode};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::SystemTime;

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
    pub producer_id: Option<ObjectId>,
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

    // Physical state
    pub geometry: GeometryInfo,
    pub status: ObjectStatusSnapshot,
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
        Option<crate::game_logic::host_temporary_weapon_behavior::TemporaryWeaponRuntimeBundle>,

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
    pub special_power_ready: bool,
    pub special_power_cooldown: f32,
    pub special_power_cooldown_remaining: f32,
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
    /// C++ DISABLED_SCRIPT_DISABLED / OBJECT_STATUS_SCRIPT_DISABLED.
    #[serde(default)]
    pub disabled_script_disabled: bool,
    /// C++ DISABLED_SCRIPT_UNDERPOWERED / OBJECT_STATUS_SCRIPT_UNPOWERED.
    #[serde(default)]
    pub disabled_script_underpowered: bool,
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
            disabled_unmanned: false,
            disabled_hacked: false,
            disabled_hacked_until_frame: 0,
            disabled_emp: false,
            disabled_emp_until_frame: 0,
            weapons_jammed: false,
            disabled_subdued: false,
            is_carbomb: false,
            hijacked: false,
            special_power_ready: true,
            special_power_cooldown: 0.0,
            special_power_cooldown_remaining: 0.0,
            active_weapon_slot: 0,
            weapon_lock_type: WeaponLockType::NotLocked,
            weapon_lock_slot: 0,
            camo_stealth_look: 0,
            detection_expires_frame: 0,
            stealth_allowed_frame: 0,
            unselectable: false,
            deployed: false,
            disabled_script_disabled: false,
            disabled_script_underpowered: false,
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
        }
    }
}

/// Module state snapshot (generic module data)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ModuleSnapshot {
    AIUpdate(AIUpdateModuleSnapshot),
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

/// AI update module snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIUpdateModuleSnapshot {
    pub current_state: String,
    pub state_machine_data: BTreeMap<String, String>,
    pub target_object: Option<ObjectId>,
    pub current_task: Option<String>,
    pub task_queue: Vec<String>,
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
    /// C++ `ProductionEntry::m_framesUnderConstruction`.  Old float-only
    /// snapshots deserialize as zero and are reconstructed once from progress
    /// by `ProductionItem` on their first production update.
    ///
    /// Keep this trailing in the serde record so legacy serialized entries
    /// retain their original template/progress/cost prefix.
    #[serde(default)]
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
    pub contained_objects: Vec<ObjectId>,
    pub max_capacity: usize,
    pub contain_type: String,
    pub exit_positions: Vec<glam::Vec3>,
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

impl ObjectSnapshot {
    /// Transfer the current Rust object record. The enclosing world validates
    /// its schema before any positional object body is consumed.
    pub(super) fn xfer_current_fields(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectSnapshot")?;

        xfer.xfer_marker_label("Id")?;
        self.id.xfer(xfer)?;

        xfer.xfer_marker_label("TemplateName")?;
        self.template_name.xfer(xfer)?;

        xfer.xfer_marker_label("Team")?;
        self.team.xfer(xfer)?;

        xfer.xfer_marker_label("PlayerId")?;
        xfer.xfer_u32(&mut self.player_id)?;

        xfer.xfer_marker_label("Geometry")?;
        self.geometry.xfer(xfer)?;

        xfer.xfer_marker_label("Status")?;
        self.status.xfer(xfer)?;

        xfer.xfer_marker_label("Health")?;
        self.health.xfer(xfer)?;

        xfer.xfer_marker_label("Movement")?;
        self.movement.xfer(xfer)?;

        xfer.xfer_marker_label("Experience")?;
        self.experience.xfer(xfer)?;

        xfer.xfer_marker_label("Weapons")?;
        xfer_vec_default(xfer, &mut self.weapons, Weapon::default())?;

        xfer.xfer_marker_label("ContainedObjects")?;
        xfer_vec_default(xfer, &mut self.contained_objects, ObjectId(0))?;

        xfer.xfer_marker_label("ContainerObject")?;
        xfer_option(xfer, &mut self.container_object, ObjectId(0))?;

        xfer.xfer_marker_label("Modules")?;
        xfer_btreemap_default(
            xfer,
            &mut self.modules,
            String::new(),
            ModuleSnapshot::AIUpdate(AIUpdateModuleSnapshot {
                current_state: String::new(),
                state_machine_data: BTreeMap::new(),
                target_object: None,
                current_task: None,
                task_queue: Vec::new(),
            }),
        )?;

        xfer.xfer_marker_label("ObjectType")?;
        self.object_type.xfer(xfer)?;

        xfer.xfer_marker_label("HackerDisableChannel")?;
        xfer_option(
            xfer,
            &mut self.hacker_disable_channel,
            HackerDisableChannelState::new(ObjectId(0), HackerDisableChannelPhase::Unpacking, 0),
        )?;

        xfer.xfer_marker_label("WeaponBarrelStates")?;
        for state in &mut self.weapon_barrel_states {
            state.xfer(xfer)?;
        }
        xfer.xfer_marker_label("LastWeaponDischargeSequence")?;
        xfer.xfer_u64(&mut self.last_weapon_discharge_sequence)?;
        xfer.xfer_marker_label("LastWeaponDischargeSlot")?;
        xfer.xfer_u8(&mut self.last_weapon_discharge_slot)?;
        xfer.xfer_marker_label("LastWeaponDischargeBarrel")?;
        xfer.xfer_u8(&mut self.last_weapon_discharge_barrel)?;
        xfer.xfer_marker_label("LastWeaponDischargeFrame")?;
        xfer.xfer_u32(&mut self.last_weapon_discharge_frame)?;

        xfer.xfer_marker_label("CollectorRuntime")?;
        xfer_option(
            xfer,
            &mut self.collector_runtime,
            CollectorRuntimeSnapshot::default(),
        )?;

        xfer.xfer_marker_label("WeaponSuspendFxFrames")?;
        xfer.xfer_vec_u32(&mut self.weapon_suspend_fx_frames)?;

        xfer.xfer_marker_label("TemporaryWeaponRuntime")?;
        xfer_option(
            xfer,
            &mut self.temporary_weapon_runtime,
            crate::game_logic::host_temporary_weapon_behavior::TemporaryWeaponRuntimeBundle::default(),
        )?;

        // v12 writer appended the Frenzy helper residual. Keep the gate on
        // V12 so a v13 world tail does not skip those object scalars.
        xfer.xfer_marker_label("WeaponBonusFrenzy")?;
        xfer.xfer_bool(&mut self.weapon_bonus_frenzy)?;
        xfer.xfer_marker_label("WeaponBonusFrenzyLevel")?;
        xfer.xfer_u8(&mut self.weapon_bonus_frenzy_level)?;
        xfer.xfer_marker_label("WeaponBonusFrenzyUntilFrame")?;
        xfer.xfer_u32(&mut self.weapon_bonus_frenzy_until_frame)?;

        // v21 appended the per-weapon clip/splash/reload residual. The
        // direct-Xfer `Weapon` record (xfer_helpers `impl XferData for Weapon`)
        // omitted these fields, so a
        // mid-clip-reload slot (C++ `Weapon::xfer` v3 persists `m_status`
        // RELOADING_CLIP + `m_ammoInClip`, Weapon.cpp:3364-3367) reset to
        // `Weapon::default()` on load while the serde path kept the values.
        // Append after the v12 gate so older streams keep their layout.
        xfer.xfer_marker_label("WeaponClipResidual")?;
        for weapon in &mut self.weapons {
            xfer.xfer_marker_label("ClipSize")?;
            xfer.xfer_u32(&mut weapon.clip_size)?;
            xfer.xfer_marker_label("ClipReloadTime")?;
            xfer.xfer_f32(&mut weapon.clip_reload_time)?;
            xfer.xfer_marker_label("SplashRadius")?;
            xfer.xfer_f32(&mut weapon.splash_radius)?;
            xfer.xfer_marker_label("ReloadingClip")?;
            xfer.xfer_bool(&mut weapon.reloading_clip)?;
            xfer.xfer_marker_label("LastBonusRof")?;
            xfer.xfer_f32(&mut weapon.last_bonus_rof)?;
        }

        xfer.xfer_marker_label("WeaponFrameClocks")?;
        for (deadline, active, reload_started) in &mut self.weapon_frame_clocks {
            xfer.xfer_u32(deadline)?;
            xfer.xfer_bool(active)?;
            xfer.xfer_u32(reload_started)?;
        }
        xfer.xfer_marker_label("WeaponBonusTargetFaerieFire")?;
        xfer.xfer_bool(&mut self.weapon_bonus_target_faerie_fire)?;
        xfer.xfer_marker_label("WeaponBonusGarrisoned")?;
        xfer.xfer_bool(&mut self.weapon_bonus_garrisoned)?;
        xfer.xfer_marker_label("WeaponFrameStatuses")?;
        for status in &mut self.weapon_frame_statuses {
            let mut value = *status as u8;
            xfer.xfer_u8(&mut value)?;
            *status = match value {
                0 => WeaponFireStatus::ReadyToFire,
                1 => WeaponFireStatus::OutOfAmmo,
                2 => WeaponFireStatus::BetweenFiringShots,
                3 => WeaponFireStatus::ReloadingClip,
                4 => WeaponFireStatus::PreAttack,
                _ => return Err(SaveLoadError::Corrupted(format!("Invalid weapon frame status: {value}"))),
            };
        }

        Ok(())
    }
}

impl Default for CollectorRuntimeSnapshot {
    fn default() -> Self {
        Self {
            owner_player_id: None,
            producer_id: None,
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

impl XferData for CollectorRuntimeSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("CollectorRuntimeSnapshot")?;
        xfer.xfer_marker_label("OwnerPlayerId")?;
        xfer_option(xfer, &mut self.owner_player_id, 0u32)?;
        xfer.xfer_marker_label("ProducerId")?;
        xfer_option(xfer, &mut self.producer_id, ObjectId(0))?;
        xfer.xfer_marker_label("PreferredDockId")?;
        xfer_option(xfer, &mut self.preferred_dock_id, ObjectId(0))?;
        xfer.xfer_marker_label("Target")?;
        xfer_option(xfer, &mut self.target, ObjectId(0))?;
        xfer.xfer_marker_label("SupplyCenterSpawnBehaviorFired")?;
        xfer.xfer_bool(&mut self.supply_center_spawn_behavior_fired)?;
        xfer.xfer_marker_label("SupplyTruckState")?;
        let mut state = self.supply_truck_state as u8;
        xfer.xfer_u8(&mut state)?;
        self.supply_truck_state = match state {
            0 => SupplyTruckState::Idle,
            1 => SupplyTruckState::Wanting,
            2 => SupplyTruckState::DockingWarehouse,
            3 => SupplyTruckState::DockingCenter,
            4 => SupplyTruckState::Regrouping,
            other => {
                return Err(SaveLoadError::Corrupted(format!(
                    "Invalid SupplyTruckState value in snapshot: {other}"
                )));
            }
        };

        xfer.xfer_marker_label("SupplyTruckForcePending")?;
        xfer.xfer_bool(&mut self.supply_truck_force_pending)?;
        xfer.xfer_marker_label("SupplyTruckNextDockActionFrame")?;
        xfer.xfer_u32(&mut self.supply_truck_next_dock_action_frame)?;
        xfer.xfer_marker_label("StoredSupplyBoxes")?;
        xfer.xfer_i32(&mut self.stored_supply_boxes)?;
        xfer.xfer_marker_label("WarehouseBoxes")?;
        xfer.xfer_i32(&mut self.warehouse_boxes)?;
        xfer.xfer_marker_label("GenericStoredSupplies")?;
        xfer.xfer_u32(&mut self.generic_stored_supplies)?;
        Ok(())
    }
}

// Implement XferData for callers that serialize a standalone current object
// record, also used by the current-schema WorldSnapshot.
impl XferData for ObjectSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        self.xfer_current_fields(xfer)
    }
}

impl XferData for GuardMode {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        let mut value = match *self {
            GuardMode::Normal => 0u8,
            GuardMode::WithoutPursuit => 1,
            GuardMode::FlyingUnitsOnly => 2,
        };
        xfer.xfer_u8(&mut value)?;
        *self = match value {
            1 => GuardMode::WithoutPursuit,
            2 => GuardMode::FlyingUnitsOnly,
            _ => GuardMode::Normal,
        };
        Ok(())
    }
}

impl XferData for ObjectInstanceGuardSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectInstanceGuardSnapshot")?;
        xfer.xfer_marker_label("ObjectId")?;
        self.object_id.xfer(xfer)?;
        xfer.xfer_marker_label("InstanceName")?;
        self.instance_name.xfer(xfer)?;
        xfer.xfer_marker_label("GuardPosition")?;
        xfer_option(xfer, &mut self.guard_position, Vec3::ZERO)?;
        xfer.xfer_marker_label("GuardTarget")?;
        xfer_option(xfer, &mut self.guard_target, ObjectId(0))?;
        xfer.xfer_marker_label("GuardRadius")?;
        xfer.xfer_f32(&mut self.guard_radius)?;
        xfer.xfer_marker_label("GuardMode")?;
        self.guard_mode.xfer(xfer)?;
        Ok(())
    }
}

impl XferData for ObjectCommandSetSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectCommandSetSnapshot")?;
        xfer.xfer_marker_label("ObjectId")?;
        self.object_id.xfer(xfer)?;
        xfer.xfer_marker_label("CommandSetOverride")?;
        self.command_set_override.xfer(xfer)?;
        Ok(())
    }
}

impl XferData for ObjectDisguiseSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectDisguiseSnapshot")?;
        xfer.xfer_marker_label("ObjectId")?;
        self.object_id.xfer(xfer)?;
        xfer.xfer_marker_label("DisguiseAsTemplate")?;
        self.disguise_as_template.xfer(xfer)?;
        xfer.xfer_marker_label("DisguiseAsTeam")?;
        xfer.xfer_u8(&mut self.disguise_as_team)?;
        xfer_option(xfer, &mut self.disguise_as_player_id, 0)?;
        xfer.xfer_marker_label("DisguisePendingTemplate")?;
        self.disguise_pending_template.xfer(xfer)?;
        xfer.xfer_marker_label("DisguisePendingTeam")?;
        xfer.xfer_u8(&mut self.disguise_pending_team)?;
        xfer_option(xfer, &mut self.disguise_pending_player_id, 0)?;
        xfer.xfer_marker_label("Disguised")?;
        xfer.xfer_bool(&mut self.disguised)?;
        xfer.xfer_marker_label("DisguiseTransitionFrames")?;
        xfer.xfer_u32(&mut self.disguise_transition_frames)?;
        xfer.xfer_marker_label("DisguiseTransitioningTo")?;
        xfer.xfer_bool(&mut self.disguise_transitioning_to)?;
        xfer.xfer_marker_label("DisguiseHalfpointReached")?;
        xfer.xfer_bool(&mut self.disguise_halfpoint_reached)?;
        Ok(())
    }
}

impl XferData for ObjectOverchargeSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectOverchargeSnapshot")?;
        xfer.xfer_marker_label("ObjectId")?;
        self.object_id.xfer(xfer)?;
        xfer.xfer_marker_label("OverchargeEnabled")?;
        xfer.xfer_bool(&mut self.overcharge_enabled)?;
        Ok(())
    }
}

impl XferData for ObjectVisionSpiedSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectVisionSpiedSnapshot")?;
        xfer.xfer_marker_label("ObjectId")?;
        self.object_id.xfer(xfer)?;
        xfer.xfer_marker_label("VisionSpiedMask")?;
        xfer.xfer_u32(&mut self.vision_spied_mask)?;
        xfer.xfer_marker_label("VisionSpiedBy")?;
        let mut len = self.vision_spied_by.len() as u32;
        xfer.xfer_u32(&mut len)?;
        self.vision_spied_by.resize(len as usize, 0);
        for count in &mut self.vision_spied_by {
            xfer.xfer_i32(count)?;
        }
        Ok(())
    }
}

impl XferData for ObjectBuilderTaskSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectBuilderTaskSnapshot")?;
        xfer.xfer_marker_label("ObjectId")?;
        self.object_id.xfer(xfer)?;
        xfer.xfer_marker_label("BuilderId")?;
        xfer_option(xfer, &mut self.builder_id, ObjectId(0))?;
        Ok(())
    }
}

impl XferData for SellListEntrySnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("SellListEntrySnapshot")?;
        xfer.xfer_marker_label("ObjectId")?;
        self.object_id.xfer(xfer)?;
        xfer.xfer_marker_label("SellFrame")?;
        xfer.xfer_u32(&mut self.sell_frame)?;
        Ok(())
    }
}

impl XferData for ObjectPersistTailSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectPersistTailSnapshot")?;
        self.object_id.xfer(xfer)?;
        xfer_option(xfer, &mut self.sole_healing_benefactor, ObjectId(0))?;
        xfer.xfer_u32(&mut self.sole_healing_benefactor_expiration_frame)?;
        xfer_option(xfer, &mut self.contained_by_frame, 0)?;
        let mut has_original_team = self.original_team.is_some();
        xfer.xfer_bool(&mut has_original_team)?;
        if has_original_team {
            let mut team = self.original_team.unwrap_or(Team::Neutral);
            xfer.xfer_team(&mut team)?;
            self.original_team = Some(team);
        } else {
            self.original_team = None;
        }
        xfer_option(xfer, &mut self.original_garrison_player_id, 0)?;
        xfer.xfer_u32(&mut self.formation_id)?;
        xfer.xfer_f32(&mut self.formation_offset[0])?;
        xfer.xfer_f32(&mut self.formation_offset[1])?;
        xfer.xfer_f32(&mut self.stealth_opacity)?;
        xfer.xfer_u8(&mut self.terrain_decal_type)?;
        xfer.xfer_f32(&mut self.terrain_decal_size)?;
        Ok(())
    }
}

impl XferData for ObjectGarrisonOriginalTeamSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectGarrisonOriginalTeamSnapshot")?;
        self.object_id.xfer(xfer)?;
        xfer.xfer_u32(&mut self.team_instance_id)?;
        xfer.xfer_string(&mut self.team_instance_name)?;
        Ok(())
    }
}

impl XferData for ObjectTriggerSlotSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectTriggerSlotSnapshot")?;
        xfer.xfer_i32(&mut self.trigger_id)?;
        xfer.xfer_string(&mut self.trigger_name)?;
        xfer.xfer_bool(&mut self.is_inside)?;
        xfer.xfer_bool(&mut self.entered)?;
        xfer.xfer_bool(&mut self.exited)?;
        Ok(())
    }
}

impl XferData for ObjectTriggerPersistSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectTriggerPersistSnapshot")?;
        self.object_id.xfer(xfer)?;
        xfer.xfer_i32(&mut self.i_x)?;
        xfer.xfer_i32(&mut self.i_y)?;
        xfer.xfer_u32(&mut self.entered_or_exited_frame)?;
        xfer_vec_default(xfer, &mut self.slots, ObjectTriggerSlotSnapshot::default())?;
        Ok(())
    }
}

impl XferData for ClientDrawableVisualSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ClientDrawableVisualSnapshot")?;
        xfer.xfer_u32(&mut self.object_id)?;
        xfer.xfer_u32(&mut self.draw_module_index)?;
        xfer.xfer_bool(&mut self.hidden)?;
        xfer.xfer_bool(&mut self.hidden_by_stealth)?;
        xfer.xfer_f32(&mut self.stealth_opacity)?;
        xfer.xfer_f32(&mut self.effective_opacity)?;
        xfer.xfer_f32(&mut self.loco_pitch)?;
        xfer.xfer_f32(&mut self.loco_roll)?;
        xfer.xfer_u32(&mut self.expiration_date)?;
        xfer.xfer_u8(&mut self.terrain_decal)?;
        super::xfer_helpers::xfer_serde_blob(xfer, &mut self.sub_object_visibility)
    }
}

impl XferData for crate::game_logic::host_cia_intelligence::HostCiaIntelligenceSpiedUnit {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("HostCiaIntelligenceSpiedUnit")?;
        self.object_id.xfer(xfer)?;
        self.location.xfer(xfer)?;
        xfer.xfer_f32(&mut self.radius)?;
        xfer.xfer_bool(&mut self.fow_reveal_ok)?;
        xfer.xfer_bool(&mut self.detected_ok)?;
        Ok(())
    }
}

impl XferData for crate::game_logic::host_cia_intelligence::HostCiaIntelligence {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("HostCiaIntelligence")?;
        xfer.xfer_u32(&mut self.captured_count)?;
        xfer.xfer_u32(&mut self.id)?;
        xfer.xfer_u32(&mut self.player_id)?;
        xfer.xfer_u32(&mut self.player_mask)?;
        self.spying_team.xfer(xfer)?;
        xfer.xfer_u32(&mut self.activate_frame)?;
        xfer.xfer_u32(&mut self.expires_frame)?;
        xfer_option(xfer, &mut self.caster_id, ObjectId(0))?;
        xfer_vec_default(
            xfer,
            &mut self.spied_units,
            crate::game_logic::host_cia_intelligence::HostCiaIntelligenceSpiedUnit {
                object_id: ObjectId(0),
                location: Vec3::ZERO,
                radius: 0.0,
                fow_reveal_ok: false,
                detected_ok: false,
            },
        )?;
        xfer.xfer_bool(&mut self.vision_spied_ok)?;
        xfer.xfer_bool(&mut self.fow_reveal_ok)?;
        xfer.xfer_bool(&mut self.detect_ok)?;
        Ok(())
    }
}

impl XferData for crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("HostCiaIntelligenceRegistry")?;
        xfer.xfer_u32(&mut self.next_id)?;
        xfer_vec_default(
            xfer,
            &mut self.active,
            crate::game_logic::host_cia_intelligence::HostCiaIntelligence {
                captured_count: 0,
                id: 0,
                player_id: 0,
                player_mask: 0,
                spying_team: Team::Neutral,
                activate_frame: 0,
                expires_frame: 0,
                caster_id: None,
                spied_units: Vec::new(),
                vision_spied_ok: false,
                fow_reveal_ok: false,
                detect_ok: false,
            },
        )?;
        xfer.xfer_u32(&mut self.activations)?;
        xfer.xfer_u32(&mut self.vision_spied)?;
        xfer.xfer_u32(&mut self.fow_reveals)?;
        xfer.xfer_u32(&mut self.detects)?;
        xfer.xfer_u32(&mut self.bonus_duration_applications)?;
        xfer.xfer_u32(&mut self.units_spied)?;
        xfer.xfer_u32(&mut self.expirations)?;
        Ok(())
    }
}

impl XferData for WeaponBarrelStateSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("WeaponBarrelStateSnapshot")?;
        xfer.xfer_marker_label("CurrentBarrel")?;
        xfer.xfer_u8(&mut self.current_barrel)?;
        xfer.xfer_marker_label("ShotsLeftOnBarrel")?;
        xfer.xfer_u32(&mut self.shots_left_on_barrel)?;
        Ok(())
    }
}

impl XferData for HackerDisableChannelState {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("HackerDisableChannelState")?;
        xfer.xfer_marker_label("TargetId")?;
        self.target_id.xfer(xfer)?;
        let mut phase = match self.phase {
            HackerDisableChannelPhase::Unpacking => 0,
            HackerDisableChannelPhase::Preparing => 1,
            HackerDisableChannelPhase::Packing => 2,
            HackerDisableChannelPhase::Approaching => 3,
        };
        xfer.xfer_marker_label("Phase")?;
        xfer.xfer_u8(&mut phase)?;
        self.phase = match phase {
            0 => HackerDisableChannelPhase::Unpacking,
            1 => HackerDisableChannelPhase::Preparing,
            2 => HackerDisableChannelPhase::Packing,
            3 => HackerDisableChannelPhase::Approaching,
            other => {
                return Err(SaveLoadError::Corrupted(format!(
                    "Invalid HackerDisableChannelPhase value in object snapshot: {other}"
                )));
            }
        };
        xfer.xfer_marker_label("RemainingSeconds")?;
        xfer.xfer_f32(&mut self.remaining_seconds)?;
        if !self.remaining_seconds.is_finite() || self.remaining_seconds < 0.0 {
            return Err(SaveLoadError::Corrupted(
                "Invalid HackerDisableChannelState remaining seconds".to_string(),
            ));
        }
        Ok(())
    }
}

impl XferData for ObjectStatusSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectStatusSnapshot")?;
        xfer.xfer_marker_label("AIState")?;
        self.ai_state.xfer(xfer)?;
        xfer.xfer_marker_label("Destroyed")?;
        xfer.xfer_bool(&mut self.destroyed)?;
        xfer.xfer_marker_label("UnderConstruction")?;
        xfer.xfer_bool(&mut self.under_construction)?;
        xfer.xfer_marker_label("Selected")?;
        xfer.xfer_bool(&mut self.selected)?;
        xfer.xfer_marker_label("Moving")?;
        xfer.xfer_bool(&mut self.moving)?;
        xfer.xfer_marker_label("Attacking")?;
        xfer.xfer_bool(&mut self.attacking)?;
        xfer.xfer_marker_label("AirborneTarget")?;
        xfer.xfer_bool(&mut self.airborne_target)?;
        xfer.xfer_marker_label("Stealthed")?;
        xfer.xfer_bool(&mut self.stealthed)?;
        xfer.xfer_marker_label("Detected")?;
        xfer.xfer_bool(&mut self.detected)?;
        xfer.xfer_marker_label("Garrisoned")?;
        xfer.xfer_bool(&mut self.garrisoned)?;
        xfer.xfer_marker_label("BeingRepaired")?;
        xfer.xfer_bool(&mut self.being_repaired)?;
        xfer.xfer_marker_label("OnFire")?;
        xfer.xfer_bool(&mut self.on_fire)?;
        xfer.xfer_marker_label("Poisoned")?;
        xfer.xfer_bool(&mut self.poisoned)?;
        xfer.xfer_marker_label("RadarJammed")?;
        xfer.xfer_bool(&mut self.radar_jammed)?;
        xfer.xfer_marker_label("DisabledUnderpowered")?;
        xfer.xfer_bool(&mut self.disabled_underpowered)?;
        xfer.xfer_marker_label("DisabledUnmanned")?;
        xfer.xfer_bool(&mut self.disabled_unmanned)?;
        xfer.xfer_marker_label("DisabledHacked")?;
        xfer.xfer_bool(&mut self.disabled_hacked)?;
        xfer.xfer_marker_label("DisabledHackedUntilFrame")?;
        xfer.xfer_u32(&mut self.disabled_hacked_until_frame)?;
        xfer.xfer_marker_label("IsCarbomb")?;
        xfer.xfer_bool(&mut self.is_carbomb)?;
        xfer.xfer_marker_label("Hijacked")?;
        xfer.xfer_bool(&mut self.hijacked)?;
        xfer.xfer_marker_label("SpecialPowerReady")?;
        xfer.xfer_bool(&mut self.special_power_ready)?;
        xfer.xfer_marker_label("SpecialPowerCooldown")?;
        xfer.xfer_f32(&mut self.special_power_cooldown)?;
        xfer.xfer_marker_label("SpecialPowerCooldownRemaining")?;
        xfer.xfer_f32(&mut self.special_power_cooldown_remaining)?;
        xfer.xfer_marker_label("ActiveWeaponSlot")?;
        xfer.xfer_u8(&mut self.active_weapon_slot)?;
        // Appended residual (ECM weapons_jammed); older binary residual saves without
        // this field fail-closed on xfer (serde JSON path uses #[serde(default)]).
        xfer.xfer_marker_label("WeaponsJammed")?;
        xfer.xfer_bool(&mut self.weapons_jammed)?;
        // Appended residual (DISABLED_EMP); older binary residual saves without
        // these fields fail-closed on xfer (serde JSON path uses #[serde(default)]).
        xfer.xfer_marker_label("DisabledEmp")?;
        xfer.xfer_bool(&mut self.disabled_emp)?;
        xfer.xfer_marker_label("DisabledEmpUntilFrame")?;
        xfer.xfer_u32(&mut self.disabled_emp_until_frame)?;
        // Appended residual (DISABLED_SUBDUED / Microwave structure cook).
        xfer.xfer_marker_label("DisabledSubdued")?;
        xfer.xfer_bool(&mut self.disabled_subdued)?;
        // Wave 79: Drawable residual StealthLook ordinal (appended).
        xfer.xfer_marker_label("CamoStealthLook")?;
        xfer.xfer_u8(&mut self.camo_stealth_look)?;
        // Appended concrete WeaponSet lock state.  Map explicitly rather than
        // relying on a Rust enum discriminant for serialized compatibility.
        let mut weapon_lock_type = weapon_lock_type_to_snapshot_value(self.weapon_lock_type);
        xfer.xfer_marker_label("WeaponLockType")?;
        xfer.xfer_u8(&mut weapon_lock_type)?;
        self.weapon_lock_type = weapon_lock_type_from_snapshot_value(weapon_lock_type);
        xfer.xfer_marker_label("WeaponLockSlot")?;
        xfer.xfer_u8(&mut self.weapon_lock_slot)?;
        // Appended residual: C++ StealthUpdate::xfer m_stealthAllowedFrame /
        // m_detectionExpiresFrame. Older binary residual saves without these
        // fields fail-closed on xfer (serde JSON path uses #[serde(default)]).
        xfer.xfer_marker_label("DetectionExpiresFrame")?;
        xfer.xfer_u32(&mut self.detection_expires_frame)?;
        xfer.xfer_marker_label("StealthAllowedFrame")?;
        xfer.xfer_u32(&mut self.stealth_allowed_frame)?;
        // Appended residual: C++ Object::xfer named UNSELECTABLE / DEPLOYED
        // plus m_scriptStatus (ObjectScriptStatusBits.h). Older binary
        // residual saves without these fields fail-closed on xfer (serde
        // JSON path uses #[serde(default)]).
        xfer.xfer_marker_label("Unselectable")?;
        xfer.xfer_bool(&mut self.unselectable)?;
        xfer.xfer_marker_label("Deployed")?;
        xfer.xfer_bool(&mut self.deployed)?;
        xfer.xfer_marker_label("DisabledScriptDisabled")?;
        xfer.xfer_bool(&mut self.disabled_script_disabled)?;
        xfer.xfer_marker_label("DisabledScriptUnderpowered")?;
        xfer.xfer_bool(&mut self.disabled_script_underpowered)?;
        xfer.xfer_marker_label("ScriptUnsellable")?;
        xfer.xfer_bool(&mut self.script_unsellable)?;
        xfer.xfer_marker_label("ScriptUnstealthed")?;
        xfer.xfer_bool(&mut self.script_unstealthed)?;
        // Appended residual: C++ Object::xfer DISABLED_PARALYZED + till-frame,
        // SpyVisionUpdate::xfer v2 timers, ParachuteContain mid-fall, and
        // StatusDamageHelper FAERIE_FIRE. Older binary residual saves without
        // these fields fail-closed on xfer (serde JSON path uses #[serde(default)]).
        xfer.xfer_marker_label("DisabledParalyzed")?;
        xfer.xfer_bool(&mut self.disabled_paralyzed)?;
        xfer.xfer_marker_label("DisabledParalyzedUntilFrame")?;
        xfer.xfer_u32(&mut self.disabled_paralyzed_until_frame)?;
        xfer.xfer_marker_label("SpyVisionDisabledUntilFrame")?;
        xfer.xfer_u32(&mut self.spy_vision_disabled_until_frame)?;
        xfer.xfer_marker_label("SpyVisionResetTimers")?;
        xfer.xfer_bool(&mut self.spy_vision_reset_timers)?;
        xfer.xfer_marker_label("SpyVisionHackTwoWakeFrame")?;
        xfer.xfer_u32(&mut self.spy_vision_hack_two_wake_frame)?;
        xfer.xfer_marker_label("Parachuting")?;
        xfer.xfer_bool(&mut self.parachuting)?;
        xfer.xfer_marker_label("ParachuteOpen")?;
        xfer.xfer_bool(&mut self.parachute_open)?;
        xfer.xfer_marker_label("ParachuteStartHeight")?;
        xfer.xfer_f32(&mut self.parachute_start_height)?;
        xfer.xfer_marker_label("ParachutePitch")?;
        xfer.xfer_f32(&mut self.parachute_pitch)?;
        xfer.xfer_marker_label("ParachuteRoll")?;
        xfer.xfer_f32(&mut self.parachute_roll)?;
        xfer.xfer_marker_label("ParachutePitchRate")?;
        xfer.xfer_f32(&mut self.parachute_pitch_rate)?;
        xfer.xfer_marker_label("ParachuteRollRate")?;
        xfer.xfer_f32(&mut self.parachute_roll_rate)?;
        xfer.xfer_marker_label("ParachuteLandingOverride")?;
        xfer_option(xfer, &mut self.parachute_landing_override, Vec3::ZERO)?;
        xfer.xfer_marker_label("ParachuteLandingOverrideSet")?;
        xfer.xfer_bool(&mut self.parachute_landing_override_set)?;
        xfer.xfer_marker_label("FaerieFire")?;
        xfer.xfer_bool(&mut self.faerie_fire)?;
        xfer.xfer_marker_label("FaerieFireUntilFrame")?;
        xfer.xfer_u32(&mut self.faerie_fire_until_frame)?;
        xfer.xfer_marker_label("DisabledHeld")?;
        xfer.xfer_bool(&mut self.disabled_held)?;
        Ok(())
    }
}

fn weapon_lock_type_to_snapshot_value(lock_type: WeaponLockType) -> u8 {
    match lock_type {
        WeaponLockType::NotLocked => 0,
        WeaponLockType::LockedTemporarily => 1,
        WeaponLockType::LockedPermanently => 2,
    }
}

fn weapon_lock_type_from_snapshot_value(value: u8) -> WeaponLockType {
    match value {
        0 => WeaponLockType::NotLocked,
        1 => WeaponLockType::LockedTemporarily,
        2 => WeaponLockType::LockedPermanently,
        _ => WeaponLockType::NotLocked,
    }
}

impl XferData for AIState {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        let mut value = match self {
            AIState::Idle => 0,
            AIState::Moving => 1,
            AIState::Attacking => 2,
            AIState::AttackMoving => 3,
            AIState::AttackingGround => 4,
            AIState::Gathering => 5,
            AIState::ReturningResources => 6,
            AIState::Constructing => 7,
            AIState::Repairing => 8,
            AIState::GuardingArea => 9,
            AIState::GuardingObject => 10,
            AIState::GuardRetaliating => 20,
            AIState::Patrolling => 11,
            AIState::Docked => 12,
            AIState::Garrisoned => 13,
            AIState::SpecialAbility => 14,
            AIState::SeekingRepair => 15,
            AIState::SeekingHealing => 16,
            AIState::Entering => 17,
            AIState::Docking => 18,
            AIState::Capturing => 19,
            AIState::FacingObject => 21,
            AIState::FacingPosition => 22,
            AIState::Panic => 23,
            AIState::Exiting => 24,
            AIState::Uninitialized => 25,
            AIState::Hunting => 26,
            AIState::JetReturningForLanding => 27,
            AIState::JetReturnToDeadAirfield => 28,
            AIState::JetCirclingDeadAirfield => 29,
            AIState::Dead => 30,
        };
        xfer.xfer_u32(&mut value)?;
        *self = match value {
            0 => AIState::Idle,
            1 => AIState::Moving,
            2 => AIState::Attacking,
            3 => AIState::AttackMoving,
            4 => AIState::AttackingGround,
            5 => AIState::Gathering,
            6 => AIState::ReturningResources,
            7 => AIState::Constructing,
            8 => AIState::Repairing,
            9 => AIState::GuardingArea,
            10 => AIState::GuardingObject,
            20 => AIState::GuardRetaliating,
            11 => AIState::Patrolling,
            12 => AIState::Docked,
            13 => AIState::Garrisoned,
            14 => AIState::SpecialAbility,
            15 => AIState::SeekingRepair,
            16 => AIState::SeekingHealing,
            17 => AIState::Entering,
            18 => AIState::Docking,
            19 => AIState::Capturing,
            21 => AIState::FacingObject,
            22 => AIState::FacingPosition,
            23 => AIState::Panic,
            24 => AIState::Exiting,
            25 => AIState::Uninitialized,
            26 => AIState::Hunting,
            27 => AIState::JetReturningForLanding,
            28 => AIState::JetReturnToDeadAirfield,
            29 => AIState::JetCirclingDeadAirfield,
            30 => AIState::Dead,
            other => {
                return Err(SaveLoadError::Corrupted(format!(
                    "Invalid AIState value in object snapshot: {}",
                    other
                )));
            }
        };
        Ok(())
    }
}

impl AIUpdateModuleSnapshot {
    fn xfer_with_continuation_encoding(
        &mut self,
        xfer: &mut dyn Xfer,
        wide: bool,
    ) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("AIUpdateModuleSnapshot")?;
        xfer.xfer_marker_label("CurrentState")?;
        self.current_state.xfer(xfer)?;
        xfer.xfer_marker_label("StateMachineData")?;
        if wide {
            const MAX_STATES: usize = 4096;
            let mut count = u32::try_from(self.state_machine_data.len())
                .map_err(|_| SaveLoadError::Corrupted("too many AI continuation states".into()))?;
            if count as usize > MAX_STATES {
                return Err(SaveLoadError::Corrupted(
                    "too many AI continuation states".into(),
                ));
            }
            xfer.xfer_u32(&mut count)?;
            if count as usize > MAX_STATES {
                return Err(SaveLoadError::Corrupted(
                    "too many AI continuation states".into(),
                ));
            }
            let mut total = 0usize;
            if xfer.get_mode() == XferMode::Load {
                let mut decoded = HashMap::new();
                for _ in 0..count {
                    let mut key = String::new();
                    let mut value = String::new();
                    xfer.xfer_string(&mut key)?;
                    total += super::xfer_helpers::xfer_ai_continuation_string(xfer, &mut value)?;
                    if total > super::xfer_helpers::MAX_AI_CONTINUATION_BYTES {
                        return Err(SaveLoadError::Corrupted(
                            "AI continuations exceed total size limit".into(),
                        ));
                    }
                    if decoded.insert(key, value).is_some() {
                        return Err(SaveLoadError::Corrupted(
                            "duplicate AI continuation state".into(),
                        ));
                    }
                }
                self.state_machine_data = decoded.into_iter().collect();
            } else {
                for (key, value) in &mut self.state_machine_data {
                    let mut key = key.clone();
                    xfer.xfer_string(&mut key)?;
                    total += super::xfer_helpers::xfer_ai_continuation_string(xfer, value)?;
                    if total > super::xfer_helpers::MAX_AI_CONTINUATION_BYTES {
                        return Err(SaveLoadError::Corrupted(
                            "AI continuations exceed total size limit".into(),
                        ));
                    }
                }
            }
        } else {
            xfer_btreemap_default(
                xfer,
                &mut self.state_machine_data,
                String::new(),
                String::new(),
            )?;
        }
        xfer.xfer_marker_label("TargetObject")?;
        xfer_option(xfer, &mut self.target_object, ObjectId(0))?;
        xfer.xfer_marker_label("CurrentTask")?;
        xfer_option(xfer, &mut self.current_task, String::new())?;
        xfer.xfer_marker_label("TaskQueue")?;
        xfer.xfer_vec_string(&mut self.task_queue)?;
        Ok(())
    }
}

impl XferData for AIUpdateModuleSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        self.xfer_with_continuation_encoding(xfer, true)
    }
}

impl XferData for ProductionQueueEntry {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        // Version the per-entry payload so old Main snapshots retain their
        // float-progress migration path.  Retail C++ stores this exact frame
        // counter in `ProductionUpdate::xferSnapshot`.
        const CURRENT_VERSION: crate::save_load::XferVersion = 3;
        let mut version = CURRENT_VERSION;
        xfer.xfer_version(&mut version, CURRENT_VERSION)?;
        xfer.xfer_marker_label("ProductionQueueEntry")?;
        xfer.xfer_marker_label("TemplateName")?;
        self.template_name.xfer(xfer)?;
        xfer.xfer_marker_label("Progress")?;
        xfer.xfer_f32(&mut self.progress)?;
        if version >= 2 {
            xfer.xfer_marker_label("ConstructionFrames")?;
            xfer.xfer_u32(&mut self.construction_frames)?;
        }
        xfer.xfer_marker_label("Cost")?;
        xfer.xfer_u32(&mut self.cost)?;
        if version >= 3 {
            xfer.xfer_marker_label("QuantityTotal")?;
            xfer.xfer_u32(&mut self.quantity_total)?;
            xfer.xfer_marker_label("QuantityProduced")?;
            xfer.xfer_u32(&mut self.quantity_produced)?;
            xfer.xfer_marker_label("IsUpgrade")?;
            xfer.xfer_bool(&mut self.is_upgrade)?;
        }
        Ok(())
    }
}

impl XferData for ProductionModuleSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ProductionModuleSnapshot")?;
        xfer.xfer_marker_label("ProductionQueue")?;
        xfer_vec_default(
            xfer,
            &mut self.production_queue,
            ProductionQueueEntry {
                template_name: String::new(),
                progress: 0.0,
                construction_frames: 0,
                cost: 0,
                quantity_total: 1,
                quantity_produced: 0,
                is_upgrade: false,
            },
        )?;
        xfer.xfer_marker_label("IsProducing")?;
        xfer.xfer_bool(&mut self.is_producing)?;
        xfer.xfer_marker_label("ProductionProgress")?;
        xfer.xfer_f32(&mut self.production_progress)?;
        xfer.xfer_marker_label("RallyPoint")?;
        xfer_option(xfer, &mut self.rally_point, glam::Vec3::ZERO)?;
        Ok(())
    }
}

impl XferData for FiringState {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        let mut disc: u32 = match self {
            FiringState::Idle => 0,
            FiringState::Acquiring => 1,
            FiringState::Firing => 2,
            FiringState::Reloading => 3,
        };
        xfer.xfer_u32(&mut disc)?;
        *self = match disc {
            0 => FiringState::Idle,
            1 => FiringState::Acquiring,
            2 => FiringState::Firing,
            3 => FiringState::Reloading,
            _ => {
                return Err(SaveLoadError::Corrupted(format!(
                    "Invalid FiringState: {disc}"
                )));
            }
        };
        Ok(())
    }
}

impl XferData for WeaponModuleSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("WeaponModuleSnapshot")?;
        xfer.xfer_marker_label("Weapons")?;
        xfer_vec_default(xfer, &mut self.weapons, Weapon::default())?;
        xfer.xfer_marker_label("CurrentTarget")?;
        xfer_option(xfer, &mut self.current_target, ObjectId(0))?;
        xfer.xfer_marker_label("FiringState")?;
        self.firing_state.xfer(xfer)?;
        Ok(())
    }
}

impl XferData for DamageState {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("DamageState")?;
        xfer.xfer_marker_label("Threshold")?;
        xfer.xfer_f32(&mut self.threshold)?;
        xfer.xfer_marker_label("EffectsActive")?;
        xfer.xfer_vec_string(&mut self.effects_active)?;
        Ok(())
    }
}

impl XferData for BodyModuleSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("BodyModuleSnapshot")?;
        xfer.xfer_marker_label("BodyType")?;
        self.body_type.xfer(xfer)?;
        xfer.xfer_marker_label("MaxHealth")?;
        xfer.xfer_f32(&mut self.max_health)?;
        xfer.xfer_marker_label("ArmorType")?;
        self.armor_type.xfer(xfer)?;
        xfer.xfer_marker_label("DamageStates")?;
        xfer_vec_default(
            xfer,
            &mut self.damage_states,
            DamageState {
                threshold: 0.0,
                effects_active: Vec::new(),
            },
        )?;
        Ok(())
    }
}

impl XferData for MovementState {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        let mut disc: u32 = match self {
            MovementState::Idle => 0,
            MovementState::Moving => 1,
            MovementState::Turning => 2,
            MovementState::Blocked => 3,
        };
        xfer.xfer_u32(&mut disc)?;
        *self = match disc {
            0 => MovementState::Idle,
            1 => MovementState::Moving,
            2 => MovementState::Turning,
            3 => MovementState::Blocked,
            _ => {
                return Err(SaveLoadError::Corrupted(format!(
                    "Invalid MovementState: {disc}"
                )));
            }
        };
        Ok(())
    }
}

impl XferData for LocomotorModuleSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("LocomotorModuleSnapshot")?;
        xfer.xfer_marker_label("LocomotorType")?;
        self.locomotor_type.xfer(xfer)?;
        xfer.xfer_marker_label("MovementState")?;
        self.movement_state.xfer(xfer)?;
        xfer.xfer_marker_label("Path")?;
        xfer_vec_vec3(xfer, &mut self.path)?;
        xfer.xfer_marker_label("PathIndex")?;
        let mut idx = self.path_index as u32;
        xfer.xfer_u32(&mut idx)?;
        self.path_index = idx as usize;
        Ok(())
    }
}

impl XferData for Force {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("Force")?;
        xfer.xfer_marker_label("Direction")?;
        self.direction.xfer(xfer)?;
        xfer.xfer_marker_label("Magnitude")?;
        xfer.xfer_f32(&mut self.magnitude)?;
        xfer.xfer_marker_label("Duration")?;
        xfer.xfer_f32(&mut self.duration)?;
        Ok(())
    }
}

impl XferData for PhysicsModuleSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("PhysicsModuleSnapshot")?;
        xfer.xfer_marker_label("Velocity")?;
        self.velocity.xfer(xfer)?;
        xfer.xfer_marker_label("AngularVelocity")?;
        xfer.xfer_f32(&mut self.angular_velocity)?;
        xfer.xfer_marker_label("Forces")?;
        xfer_vec_default(
            xfer,
            &mut self.forces,
            Force {
                direction: glam::Vec3::ZERO,
                magnitude: 0.0,
                duration: 0.0,
            },
        )?;
        Ok(())
    }
}

impl XferData for ContainModuleSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ContainModuleSnapshot")?;
        xfer.xfer_marker_label("ContainedObjects")?;
        xfer_vec_default(xfer, &mut self.contained_objects, ObjectId(0))?;
        xfer.xfer_marker_label("MaxCapacity")?;
        let mut cap = self.max_capacity as u32;
        xfer.xfer_u32(&mut cap)?;
        self.max_capacity = cap as usize;
        xfer.xfer_marker_label("ContainType")?;
        self.contain_type.xfer(xfer)?;
        xfer.xfer_marker_label("ExitPositions")?;
        xfer_vec_vec3(xfer, &mut self.exit_positions)?;
        Ok(())
    }
}

impl XferData for UpgradeModuleSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("UpgradeModuleSnapshot")?;
        xfer.xfer_marker_label("ActiveUpgrades")?;
        xfer.xfer_vec_string(&mut self.active_upgrades)?;
        xfer.xfer_marker_label("UpgradeProgress")?;
        xfer_btreemap_default(xfer, &mut self.upgrade_progress, String::new(), 0.0f32)?;
        Ok(())
    }
}

impl XferData for ModuleSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ModuleSnapshot")?;
        let mut disc: u32 = match self {
            ModuleSnapshot::AIUpdate(_) => 15,
            ModuleSnapshot::Production(_) => 1,
            ModuleSnapshot::Weapon(_) => 2,
            ModuleSnapshot::Body(_) => 3,
            ModuleSnapshot::Locomotor(_) => 4,
            ModuleSnapshot::Physics(_) => 5,
            ModuleSnapshot::Contain(_) => 6,
            ModuleSnapshot::Upgrade(_) => 7,
            ModuleSnapshot::DozerTasks(_) => 10,
            ModuleSnapshot::ActiveDozerTask(_) => 23,
            ModuleSnapshot::BaseAi(_) => 14,
            ModuleSnapshot::ActiveWeaponStatus(_) => 16,
            ModuleSnapshot::OpenContainEntered(_) => 17,
            ModuleSnapshot::OpenContainDoor(_) => 18,
            ModuleSnapshot::CaveContain { .. } => 19,
            ModuleSnapshot::QueueExit(_) => 20,
            ModuleSnapshot::ObjectTransform(_) => 21,
            ModuleSnapshot::FollowPath(_) => 22,
        };
        xfer.xfer_u32(&mut disc)?;
        if xfer.get_mode() == XferMode::Save {
            match self {
                ModuleSnapshot::AIUpdate(d) => d.xfer(xfer)?,
                ModuleSnapshot::Production(d) => d.xfer(xfer)?,
                ModuleSnapshot::Weapon(d) => d.xfer(xfer)?,
                ModuleSnapshot::Body(d) => d.xfer(xfer)?,
                ModuleSnapshot::Locomotor(d) => d.xfer(xfer)?,
                ModuleSnapshot::Physics(d) => d.xfer(xfer)?,
                ModuleSnapshot::Contain(d) => d.xfer(xfer)?,
                ModuleSnapshot::Upgrade(d) => d.xfer(xfer)?,
                ModuleSnapshot::DozerTasks(d) => d.xfer(xfer)?,
                ModuleSnapshot::ActiveDozerTask(d) => d.write_xfer(xfer)?,
                ModuleSnapshot::BaseAi(d) => d.xfer(xfer)?,
                ModuleSnapshot::FollowPath(index) => xfer.xfer_u32(index)?,
                ModuleSnapshot::ObjectTransform(matrix) => {
                    for value in matrix {
                        xfer.xfer_f32(value)?;
                    }
                }
                ModuleSnapshot::ActiveWeaponStatus(status) => {
                    let mut value = *status as u8;
                    xfer.xfer_u8(&mut value)?;
                }
                ModuleSnapshot::OpenContainEntered(player_id) => xfer.xfer_u32(player_id)?,
                ModuleSnapshot::OpenContainDoor(countdown) => xfer.xfer_u32(countdown)?,
                ModuleSnapshot::CaveContain {
                    needs_build_complete,
                    cave_index,
                } => {
                    xfer.xfer_bool(needs_build_complete)?;
                    xfer.xfer_i32(cave_index)?;
                }
                ModuleSnapshot::QueueExit(state) => {
                    xfer.xfer_u32(&mut state.delay_frames)?;
                    xfer.xfer_u32(&mut state.burst_remaining)?;
                    xfer.xfer_bool(&mut state.initialized)?;
                }
            }
        } else {
            *self = match disc {
                0 | 15 => {
                    let mut d = AIUpdateModuleSnapshot {
                        current_state: String::new(),
                        state_machine_data: BTreeMap::new(),
                        target_object: None,
                        current_task: None,
                        task_queue: Vec::new(),
                    };
                    d.xfer_with_continuation_encoding(xfer, disc == 15)?;
                    ModuleSnapshot::AIUpdate(d)
                }
                1 => {
                    let mut d = ProductionModuleSnapshot {
                        production_queue: Vec::new(),
                        is_producing: false,
                        production_progress: 0.0,
                        rally_point: None,
                    };
                    d.xfer(xfer)?;
                    ModuleSnapshot::Production(d)
                }
                2 => {
                    let mut d = WeaponModuleSnapshot {
                        weapons: Vec::new(),
                        current_target: None,
                        firing_state: FiringState::Idle,
                    };
                    d.xfer(xfer)?;
                    ModuleSnapshot::Weapon(d)
                }
                3 => {
                    let mut d = BodyModuleSnapshot {
                        body_type: String::new(),
                        max_health: 0.0,
                        armor_type: String::new(),
                        damage_states: Vec::new(),
                    };
                    d.xfer(xfer)?;
                    ModuleSnapshot::Body(d)
                }
                4 => {
                    let mut d = LocomotorModuleSnapshot {
                        locomotor_type: String::new(),
                        movement_state: MovementState::Idle,
                        path: Vec::new(),
                        path_index: 0,
                    };
                    d.xfer(xfer)?;
                    ModuleSnapshot::Locomotor(d)
                }
                5 => {
                    let mut d = PhysicsModuleSnapshot {
                        velocity: glam::Vec3::ZERO,
                        angular_velocity: 0.0,
                        forces: Vec::new(),
                    };
                    d.xfer(xfer)?;
                    ModuleSnapshot::Physics(d)
                }
                6 => {
                    let mut d = ContainModuleSnapshot {
                        contained_objects: Vec::new(),
                        max_capacity: 0,
                        contain_type: String::new(),
                        exit_positions: Vec::new(),
                    };
                    d.xfer(xfer)?;
                    ModuleSnapshot::Contain(d)
                }
                7 => {
                    let mut d = UpgradeModuleSnapshot {
                        active_upgrades: Vec::new(),
                        upgrade_progress: BTreeMap::new(),
                    };
                    d.xfer(xfer)?;
                    ModuleSnapshot::Upgrade(d)
                }
                10 => {
                    let mut d = DozerTaskObjectSnapshot::default();
                    d.xfer(xfer)?;
                    ModuleSnapshot::DozerTasks(d)
                }
                23 => ModuleSnapshot::ActiveDozerTask(
                    super::dozer_task_module::ActiveDozerTaskSnapshot::read_xfer(xfer)?,
                ),
                14 => {
                    let mut d = super::base_ai_machine_persist::BaseAiObjectSnapshot::default();
                    d.xfer(xfer)?;
                    ModuleSnapshot::BaseAi(d)
                }
                22 => {
                    let mut index = 0;
                    xfer.xfer_u32(&mut index)?;
                    ModuleSnapshot::FollowPath(index)
                }
                21 => {
                    let mut matrix = [0.0; 16];
                    for value in &mut matrix {
                        xfer.xfer_f32(value)?;
                    }
                    ModuleSnapshot::ObjectTransform(matrix)
                }
                16 => {
                    let mut value = 0;
                    xfer.xfer_u8(&mut value)?;
                    ModuleSnapshot::ActiveWeaponStatus(match value {
                        0 => WeaponFireStatus::ReadyToFire,
                        1 => WeaponFireStatus::OutOfAmmo,
                        2 => WeaponFireStatus::BetweenFiringShots,
                        3 => WeaponFireStatus::ReloadingClip,
                        4 => WeaponFireStatus::PreAttack,
                        _ => {
                            return Err(SaveLoadError::Corrupted(format!(
                                "Invalid active weapon status: {value}"
                            )));
                        }
                    })
                }
                17 => {
                    let mut player_id = 0;
                    xfer.xfer_u32(&mut player_id)?;
                    ModuleSnapshot::OpenContainEntered(player_id)
                }
                18 => {
                    let mut countdown = 0;
                    xfer.xfer_u32(&mut countdown)?;
                    ModuleSnapshot::OpenContainDoor(countdown)
                }
                19 => {
                    let mut needs_build_complete = false;
                    let mut cave_index = 0;
                    xfer.xfer_bool(&mut needs_build_complete)?;
                    xfer.xfer_i32(&mut cave_index)?;
                    ModuleSnapshot::CaveContain {
                        needs_build_complete,
                        cave_index,
                    }
                }
                20 => {
                    let mut state = crate::game_logic::buildings::ProductionExitRuntimeState::default();
                    xfer.xfer_u32(&mut state.delay_frames)?;
                    xfer.xfer_u32(&mut state.burst_remaining)?;
                    xfer.xfer_bool(&mut state.initialized)?;
                    ModuleSnapshot::QueueExit(state)
                }
                _ => {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Invalid ModuleSnapshot: {disc}"
                    )));
                }
            };
        }
        Ok(())
    }
}

impl XferData for UnitSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("UnitSnapshot")?;
        xfer.xfer_marker_label("UnitType")?;
        self.unit_type.xfer(xfer)?;
        xfer.xfer_marker_label("FormationPosition")?;
        xfer_option(xfer, &mut self.formation_position, glam::Vec3::ZERO)?;
        xfer.xfer_marker_label("FormationId")?;
        xfer_option(xfer, &mut self.formation_id, 0u32)?;
        xfer.xfer_marker_label("GroupId")?;
        xfer_option(xfer, &mut self.group_id, 0u32)?;
        xfer.xfer_marker_label("Waypoints")?;
        xfer_vec_vec3(xfer, &mut self.waypoints)?;
        Ok(())
    }
}

impl XferData for BuildingSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("BuildingSnapshot")?;
        xfer.xfer_marker_label("BuildingType")?;
        self.building_type.xfer(xfer)?;
        xfer.xfer_marker_label("ConstructionProgress")?;
        xfer.xfer_f32(&mut self.construction_progress)?;
        xfer.xfer_marker_label("PowerProvided")?;
        xfer.xfer_i32(&mut self.power_provided)?;
        xfer.xfer_marker_label("PowerRequired")?;
        xfer.xfer_i32(&mut self.power_required)?;
        xfer.xfer_marker_label("IsPowered")?;
        xfer.xfer_bool(&mut self.is_powered)?;
        xfer.xfer_marker_label("ConnectedBuildings")?;
        xfer_vec_default(xfer, &mut self.connected_buildings, ObjectId(0))?;
        Ok(())
    }
}

impl XferData for ProjectileSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ProjectileSnapshot")?;
        xfer.xfer_marker_label("ProjectileType")?;
        self.projectile_type.xfer(xfer)?;
        xfer.xfer_marker_label("SourceObject")?;
        self.source_object.xfer(xfer)?;
        xfer.xfer_marker_label("TargetObject")?;
        xfer_option(xfer, &mut self.target_object, ObjectId(0))?;
        xfer.xfer_marker_label("TargetPosition")?;
        self.target_position.xfer(xfer)?;
        xfer.xfer_marker_label("FlightTime")?;
        xfer.xfer_f32(&mut self.flight_time)?;
        xfer.xfer_marker_label("MaxFlightTime")?;
        xfer.xfer_f32(&mut self.max_flight_time)?;
        Ok(())
    }
}

impl XferData for ResourceSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ResourceSnapshot")?;
        xfer.xfer_marker_label("ResourceType")?;
        self.resource_type.xfer(xfer)?;
        xfer.xfer_marker_label("Amount")?;
        xfer.xfer_u32(&mut self.amount)?;
        xfer.xfer_marker_label("DepletionRate")?;
        xfer.xfer_f32(&mut self.depletion_rate)?;
        xfer.xfer_marker_label("IsInfinite")?;
        xfer.xfer_bool(&mut self.is_infinite)?;
        Ok(())
    }
}

impl XferData for ObjectTypeSnapshot {
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        xfer.xfer_marker_label("ObjectTypeSnapshot")?;
        let mut disc: u32 = match self {
            ObjectTypeSnapshot::Unit(_) => 0,
            ObjectTypeSnapshot::Building(_) => 1,
            ObjectTypeSnapshot::Projectile(_) => 2,
            ObjectTypeSnapshot::Resource(_) => 3,
        };
        xfer.xfer_u32(&mut disc)?;
        if xfer.get_mode() == XferMode::Save {
            match self {
                ObjectTypeSnapshot::Unit(d) => d.xfer(xfer)?,
                ObjectTypeSnapshot::Building(d) => d.xfer(xfer)?,
                ObjectTypeSnapshot::Projectile(d) => d.xfer(xfer)?,
                ObjectTypeSnapshot::Resource(d) => d.xfer(xfer)?,
            }
        } else {
            *self = match disc {
                0 => {
                    let mut d = UnitSnapshot {
                        unit_type: String::new(),
                        formation_position: None,
                        formation_id: None,
                        group_id: None,
                        waypoints: Vec::new(),
                    };
                    d.xfer(xfer)?;
                    ObjectTypeSnapshot::Unit(d)
                }
                1 => {
                    let mut d = BuildingSnapshot {
                        building_type: String::new(),
                        construction_progress: 0.0,
                        power_provided: 0,
                        power_required: 0,
                        is_powered: false,
                        connected_buildings: Vec::new(),
                    };
                    d.xfer(xfer)?;
                    ObjectTypeSnapshot::Building(d)
                }
                2 => {
                    let mut d = ProjectileSnapshot {
                        projectile_type: String::new(),
                        source_object: ObjectId(0),
                        target_object: None,
                        target_position: glam::Vec3::ZERO,
                        flight_time: 0.0,
                        max_flight_time: 0.0,
                    };
                    d.xfer(xfer)?;
                    ObjectTypeSnapshot::Projectile(d)
                }
                3 => {
                    let mut d = ResourceSnapshot {
                        resource_type: String::new(),
                        amount: 0,
                        depletion_rate: 0.0,
                        is_infinite: false,
                    };
                    d.xfer(xfer)?;
                    ObjectTypeSnapshot::Resource(d)
                }
                _ => {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Invalid ObjectTypeSnapshot: {disc}"
                    )));
                }
            };
        }
        Ok(())
    }
}
