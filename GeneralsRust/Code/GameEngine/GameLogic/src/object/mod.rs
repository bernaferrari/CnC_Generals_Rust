//! Object module - Rust conversion of C++ Object class
//!
//! Simple base object for all game entities. Objects are manipulated via the GameLogic singleton.
//! Author: Michael S. Booth, October 2000 (C++ version)
//! Rust conversion: 2025

mod ai_locomotor_queries;
mod attack_fire;


pub mod armor;
pub mod behavior;
pub mod body;
pub mod collide;
pub mod contain;
pub mod crate_system;
pub mod damage;
pub mod destroy;
pub mod die;
pub mod draw;
pub mod helper;
pub mod production;
pub mod special_power_interface_cast;
pub mod special_power_module;
pub mod special_power_template;
pub mod special_power_types;
pub mod special_powers;
pub mod update;
pub mod upgrade;
pub mod weapon;
// pub mod update_modules;
// pub mod concrete_update_modules;
pub mod drawable;
pub(crate) use drawable::DrawableArcExt;
pub mod firing_tracker;
pub mod ghost_object;
pub mod locomotor;
pub mod object;
pub mod object_creation_list;
pub mod object_factory;
pub mod object_types;
mod partition_data;
pub mod partition_manager;
pub(crate) use partition_data::PartitionData;

pub mod registry;
pub mod simple_object;
pub mod structure;
pub mod types;
#[path = "unit/mod.rs"]
pub mod unit;
pub mod w3d_ghost_object;
pub mod weapon_set;
pub(crate) use crate::common::types::ObjectStatusTypes;

use std::any::Any;
use std::fmt;
use std::sync::{Arc, Mutex, RwLock, Weak};

use game_engine::common::thing::module::{self as engine_module, Module, ModuleDataHandle, ModuleDataRead, ModuleInterfaceType, TimeOfDay};
use log::warn;

// Forward declarations - assume these exist in other modules
use crate::common::{AsciiString, Color, CommandSourceType, Coord3D, DisabledMaskType, DisabledType, FormationID, GeometryInfo, ICoord3D, Int, KindOf, KindOfMask, LOGICFRAMES_PER_SECOND, Matrix3D, NameKeyType, ObjectID, ObjectShroudStatus, ObjectStatusMaskType, PathfindLayerEnum, PlayerMaskType, Real, Relationship, ThingTemplate, UnsignedInt, UpgradeMaskType, VeterancyLevel, WeaponBonusConditionFlags};
use game_engine::common::game_common::FOREVER;

// Type alias for CommandSource

use crate::common::types::WeaponBonusConditionType;
use crate::damage::{DamageInfo, DamageType, DeathType};
use crate::experience::ExperienceTracker;
use crate::helpers::FiringTracker;
use crate::modules::{
    AIAttitudeType, AIUpdateInterface, AIUpdateInterfaceExt, BehaviorModuleInterface,
    BodyModuleInterface, BodyModuleInterfaceExt, ContainModuleInterface, DockUpdateInterface,
    RailedTransportDockUpdateInterface,
    SpecialPowerModuleInterface, UpdateModulePtr,
};
use crate::object::drawable::Drawable;
use crate::object::helper::{ObjectDefectionHelper, ObjectRepulsorHelper, ObjectSMCHelper, ObjectWeaponStatusHelper, StatusDamageHelper, SubdualDamageHelper, TempWeaponBonusHelper};
use crate::object::registry::OBJECT_REGISTRY;

/// Wave 264: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

use crate::object::special_power_types::{SpecialPowerMask, SpecialPowerType};
use crate::player::{Player, PlayerIndex, player_list};
use crate::stealth_update::StealthUpdateHandle;
use crate::team::{Team, TeamID};
use crate::weapon::{
    Weapon, WeaponSet, WeaponSlotType,
};

macro_rules! typed_upgrade_mut {
    ($name:ident, $ty:ty) => {
        fn $name(module: &mut dyn Module) -> Option<&mut $ty> {
            module.as_any_mut().downcast_mut::<$ty>()
        }
    };
}

typed_upgrade_mut!(
    radar_upgrade_mut,
    crate::object::upgrade::radar_upgrade::RadarUpgrade
);
typed_upgrade_mut!(
    power_plant_upgrade_mut,
    crate::object::upgrade::power_plant_upgrade::PowerPlantUpgrade
);
typed_upgrade_mut!(
    cost_modifier_upgrade_mut,
    crate::object::upgrade::cost_modifier_upgrade::CostModifierUpgrade
);

/// Physics has a second, typed interface. Keep one canonical lock for the
/// module and that interface, and validate the concrete type at admission.
enum InstalledModule {
    General(Mutex<Box<dyn Module>>),
    Physics(Arc<Mutex<physics_interfaces::PhysicsModule>>),
}

pub(crate) struct ModuleEntry {
    name: AsciiString,
    tag: AsciiString,
    interface_mask: ModuleInterfaceType,
    module_data: ModuleDataHandle,
    module: InstalledModule,
    has_flight_deck: bool,
    has_stealth: bool,
    has_spy_vision: bool,
}

impl fmt::Debug for ModuleEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleEntry")
            .field("name", &self.name)
            .field("tag", &self.tag)
            .field("interface_mask", &self.interface_mask)
            .finish()
    }
}

impl ModuleEntry {

    fn name(&self) -> &AsciiString {
        &self.name
    }

    fn mask(&self) -> ModuleInterfaceType {
        self.interface_mask
    }

    fn supports(&self, interface: ModuleInterfaceType) -> bool {
        self.interface_mask.0 & interface.0 != 0
    }

    fn data(&self) -> &ModuleDataHandle {
        &self.module_data
    }

    fn with_module<F, R>(&self, func: F) -> R
    where
        F: FnOnce(&mut dyn Module) -> R,
    {
        match &self.module {
            InstalledModule::General(module) => func(crate::lock_or_recover(module).as_mut()),
            InstalledModule::Physics(module) => func(&mut *crate::lock_or_recover(module)),
        }
    }

    fn try_with_module<F, R>(&self, func: F) -> Option<R>
    where
        F: FnOnce(&mut dyn Module) -> R,
    {
        match &self.module {
            InstalledModule::General(module) => Some(func(module.try_lock().ok()?.as_mut())),
            InstalledModule::Physics(module) => Some(func(&mut *module.try_lock().ok()?)),
        }
    }
}

/// Installed class identity is immutable. Wake selection must not inspect a
/// proxy that may already be executing under its write guard.
struct InstalledUpdateRegistration {
    initial_wake_frame: UnsignedInt,
    // Stable within this Object: entries append until registrations are retired.
    module_index: Option<usize>,
    module: UpdateModulePtr,
}

#[derive(Debug, Clone)]
pub(crate) struct BehaviorModuleHandle {
    entry: Arc<ModuleEntry>,
}

impl BehaviorModuleHandle {
    fn new(entry: Arc<ModuleEntry>) -> Self {
        Self { entry }
    }

    pub(crate) fn with_module<F, R>(&self, func: F) -> R
    where
        F: FnOnce(&mut dyn Module) -> R,
    {
        self.entry.with_module(func)
    }

    pub(crate) fn try_with_module<F, R>(&self, func: F) -> Option<R>
    where
        F: FnOnce(&mut dyn Module) -> R,
    {
        self.entry.try_with_module(func)
    }
}

#[derive(Clone)]
struct BehaviorModuleProxy {
    entry: Arc<ModuleEntry>,
}

impl BehaviorModuleProxy {
    fn new(entry: Arc<ModuleEntry>) -> Self {
        Self { entry }
    }
}

impl engine_module::Module for BehaviorModuleProxy {
    fn get_module_name_key(&self) -> NameKeyType {
        self.entry
            .with_module(|module| module.get_module_name_key())
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.entry
            .with_module(|module| module.get_module_tag_name_key())
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(self.entry.data())
    }

    fn on_object_created(&mut self) {
        self.entry.with_module(|module| module.on_object_created());
    }

    fn on_drawable_bound_to_object(&mut self) {
        self.entry
            .with_module(|module| module.on_drawable_bound_to_object());
    }

    fn preload_assets(&mut self, time_of_day: TimeOfDay) {
        self.entry
            .with_module(|module| module.preload_assets(time_of_day));
    }

    fn on_delete(&mut self) {
        self.entry.with_module(|module| module.on_delete());
    }
}

// Constants
pub(crate) const MAX_PLAYER_COUNT: usize = crate::common::MAX_PLAYER_COUNT;
pub(crate) const DISABLED_COUNT: usize = DisabledType::CONCRETE.len();
pub(crate) use crate::common::CONSTRUCTION_COMPLETE;
pub(crate) const NEVER: UnsignedInt = 0xFFFFFFFF;
pub(crate) const INVALID_ID: ObjectID = 0;

// Enumerations (moved to generals_game_domain::primitives under hq-z1ahpj.1;
// re-exported so `gamelogic::object::X` keeps resolving for logic-side users)
pub(crate) use generals_game_domain::primitives::ObjectScriptStatusBit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Private status bits for Object
#[repr(u8)]
enum ObjectPrivateStatusBits {
    EffectivelyDead = 1 << 0,
    UndetectedDefector = 1 << 1,
    Captured = 1 << 2,
    OffMap = 1 << 3,
}

/// Sighting information for partition management
#[derive(Debug, Clone)]
pub(crate) struct SightingInfo {
    where_pos: Coord3D,
    how_far: Real,
    for_whom: PlayerMaskType,
    data: UnsignedInt,
}

impl Default for SightingInfo {
    fn default() -> Self {
        Self::new()
    }
}

impl SightingInfo {
    pub(crate) fn new() -> Self {
        Self {
            where_pos: Coord3D::new(0.0, 0.0, 0.0),
            how_far: 0.0,
            for_whom: PlayerMaskType::none(),
            data: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::new();
    }

    pub(crate) fn is_invalid(&self) -> bool {
        self.how_far == 0.0
    }
}

/// Radar object data (shared with the Common radar system).
pub(crate) type RadarObject = game_engine::common::system::radar::RadarObject;

// PartitionData lives in `partition_data.rs` (C++ PartitionData::getShroudedStatus).

/// Polygon trigger for area detection.
pub(crate) use crate::polygon_trigger::PolygonTrigger;

/// Waypoint for movement and targeting.

/// Command button for UI interaction.
pub use crate::command_button::CommandButton;

pub(crate) use special_power_template::SpecialPowerTemplate;

/// Errors that can occur during Object operations
#[derive(Debug, Clone, thiserror::Error)]
pub(crate) enum ObjectError {
    #[error("Object is already dead")]
    AlreadyDead,

    #[error("Invalid damage amount: {0}")]
    InvalidDamage(f32),

    #[error("Object is invulnerable to this damage")]
    Invulnerable,

    #[error("Object has no body module")]
    NoBodyModule,

    #[error("Body module has indestructible body")]
    IndestructibleBody,

    #[error("Lock was poisoned")]
    LockPoisoned,

    #[error("Body module error: {0}")]
    BodyModuleError(String),

    #[error("No weapon available")]
    NoWeapon,

    #[error("Weapon is not ready to fire")]
    WeaponNotReady,

    #[error("Target is invalid or destroyed")]
    TargetInvalid,

    #[error("A weapon impact is waiting for an object borrow")]
    WeaponImpactBusy,

    #[error("Weapon fire failed: {0}")]
    WeaponFireFailed(String),

    #[error("Physics system not available")]
    NoPhysicsSystem,

    #[error("Invalid object state")]
    InvalidState,
}

/// Immediate GameLogic-owned work emitted while an Object is being destroyed.
pub(crate) enum ObjectDestroyServiceAction {
    UnregisterUpdateModule(UpdateModulePtr),
    MarkTriggerAreasChanged,
    NotifyObjectCountChanged,
    SendObjectDestroyed,
    /// C++ `TheGameLogic->destroyObject(child)` issued from a module
    /// destructor; the driving owner appends the child to its destroy list.
    DestroyObject(ObjectID),
}

/// Narrow deletion services the driving GameLogic hands to onDelete phases so
/// a module can destroy a child object synchronously through that owner
/// (C++ `TheGameLogic->destroyObject`) without any global world lookup.
pub(crate) trait ObjectDeletionServices {
    fn refresh_destroyed_partition(&mut self, object: &mut Object);
}

/// Runtime cleanup phase; save data continues to use the C++ status bits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ObjectLifecycle {
    Alive,
    DestroyNotified,
    Finalized,
}

struct InstalledStealth {
    controller: StealthUpdateHandle,
    disguise_identity: crate::stealth_update::DisguiseIdentityHandle,
}

/// C++ Object.cpp:299–384 installs the helpers before authored behavior modules.
#[derive(Default)]
struct ObjectHelpers {
    repulsor: Option<ObjectRepulsorHelper>,
    smc: Option<ObjectSMCHelper>,
    weapon_status: Option<Box<ObjectWeaponStatusHelper>>,
    defection: Option<ObjectDefectionHelper>,
    status_damage: Option<Box<StatusDamageHelper>>,
    subdual_damage: Option<Box<SubdualDamageHelper>>,
    temp_weapon_bonus: Option<Box<TempWeaponBonusHelper>>,
    firing_tracker: Option<Box<FiringTracker>>,
}

/// The last contributions this object made to the partition grid. Removal
/// uses the original position, radius and player mask even after a move.
#[derive(Default)]
struct PartitionSightings {
    look: SightingInfo,
    reveal_all: SightingInfo,
    shroud: SightingInfo,
    threat: SightingInfo,
    value: SightingInfo,
}

/// Ordered authored modules own the behavior state. The remaining handles
/// are installed views of those same entries, never independent copies.
#[derive(Default)]
struct InstalledModules {
    behaviors: Vec<BehaviorInterfaceHandle>,
    entries: Vec<Arc<ModuleEntry>>,
    updates: Vec<InstalledUpdateRegistration>,
    body: Option<Arc<Mutex<dyn BodyModuleInterface>>>,
    contain: Option<Arc<Mutex<dyn ContainModuleInterface>>>,
    stealth: Option<InstalledStealth>,
    ai: Option<Arc<Mutex<dyn AIUpdateInterface>>>,
    physics: Option<PhysicsInterfaceHandle>,
    helpers: ObjectHelpers,
    ready: bool,
}

struct ObjectVision {
    sightings: PartitionSightings,
    spies: generals_sim::object::VisionSpies,
    range: Real,
    clearing_range: Real,
    shroud_range: Real,
    visible: [bool; MAX_PLAYER_COUNT],
    observed_frame: Option<UnsignedInt>,
}

/// The exact admitted team takes precedence over lookup by restored ID.
/// An expired roster must not fall through to a peer world's active player.
#[derive(Default)]
struct TeamMembership {
    id: Option<TeamID>,
    pin: Option<Arc<RwLock<Team>>>,
    roster: Option<Weak<RwLock<crate::player::PlayerList>>>,
}

#[derive(Clone, Copy)]
struct PassengerLink {
    container: ObjectID,
    entered: UnsignedInt,
}

struct Construction {
    producer: ObjectID,
    builder: ObjectID,
    percent: Real,
    upgrades: UpgradeMaskType,
}

impl Default for Construction {
    fn default() -> Self {
        Self {
            producer: INVALID_ID,
            builder: INVALID_ID,
            percent: CONSTRUCTION_COMPLETE,
            upgrades: UpgradeMaskType::none(),
        }
    }
}

/// Thing::m_transform remains authoritative. Never reconstruct a serialized
/// matrix from the derived geometry position and angle.
struct ObjectPose {
    matrix: Matrix3D,
    geometry: GeometryInfo,
    health_box_offset: Coord3D,
    layer: PathfindLayerEnum,
}

struct ObjectFlags {
    status: ObjectStatusMaskType,
    private: u8,
    script: u8,
    selectable: bool,
}

/// GameLogic entity and its installed behaviors.
pub(crate) struct Object {
    id: ObjectID,
    /// Copied from the AI before set_position while that mutex is already held.
    pub(crate) cached_main_turret_yaw: f32,
    pub(crate) cached_main_turret_pitch: f32,
    pub(crate) cached_main_turret_valid: bool,
    pub(crate) attack_fire: attack_fire::AttackFireState,
    name: AsciiString,
    thing_template: Arc<dyn ThingTemplate>,
    flags: ObjectFlags,
    pose: ObjectPose,
    membership: TeamMembership,
    owner_world: Option<Weak<crate::system::engine_stores::WorldServices>>,
    /// Exact identity for callbacks that already hold the object write guard.
    admission: Weak<RwLock<Object>>,
    installed: InstalledModules,
    partition_data: Option<Box<PartitionData>>,
    radar_data: Option<Box<RadarObject>>,
    vision: ObjectVision,
    passenger: Option<PassengerLink>,
    construction: Construction,

    // Group membership
    group_id: Option<u32>,

    // Experience and combat
    experience_tracker: Option<Box<ExperienceTracker>>,

    // Weapons and combat
    pub(crate) weapon_set: WeaponSet,
    weapon_bonus_condition: WeaponBonusConditionFlags,
    special_power_bits: SpecialPowerMask,

    // Disabled states
    disables: disabled::DisableState,

    // Trigger areas
    trigger_areas: trigger_areas::TriggerAreas,

    // Formation
    formation_id: FormationID,

    // Command overrides
    command_set_string_override: AsciiString,

    // Drawable association. NOT single-owner: this is a shared handle, not the
    // owner. The authoritative owner is the client-side registry
    // (`TheGameClient` `ClientVisualState::drawables`), which also holds
    // objectless drawables (beams, lockon cursors, ropes). Other live borrows
    // of the same `Arc`: `Drawable.attachments`, chinook `RopeInfo::
    // rope_drawable`, garrison `GarrisonPointData::effect`, and the
    // presentation frame, which reads registry entries at render time
    // (`Main/src/presentation_frame/queries.rs`). C++ mirrors this with the
    // Drawable owned by the client DrawableManager and `Object::m_drawable` a
    // raw pointer; `Option<Box<Drawable>>` would orphan objectless drawables.
    drawable: Option<Arc<RwLock<Drawable>>>,

    single_use_command_used: bool,
    is_receiving_difficulty_bonus: bool,

    /// onDestroy and the destructor run at distinct C++ frame boundaries.
    lifecycle: ObjectLifecycle,
    /// Compatibility publication admits ambient destructor adapters. Prepared
    /// factory objects have no such admission; dropping them releases local data.
    ambient_lifecycle_admitted: bool,

    #[cfg(any(debug_assertions, feature = "internal"))]
    has_died_already: bool,
}

impl fmt::Debug for Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Object")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("template", &self.thing_template.get_name())
            .finish()
    }
}

// Inherent Object methods and later trait impls live in sibling files.
mod physics_interfaces;
pub(crate) use physics_interfaces::PhysicsInterfaceHandle;
mod behavior_interfaces;
pub(crate) use behavior_interfaces::BehaviorInterfaceHandle;
mod capture;
mod die_hooks;
mod disabled;
mod init;
mod object_combat;
mod object_impl_imports;
mod object_lifecycle;
pub(crate) use object_lifecycle::DeleteOwner;
mod object_modules;
mod object_owned_death;
mod object_partition_services;
mod object_queries;
mod object_special_power;
mod object_status;
#[cfg(test)]
mod object_tests;
mod object_thing;
mod object_triggers;
mod trigger_areas;
mod object_update;
mod object_upgrade;
mod object_vision;
pub(crate) mod object_crc;
mod status_cmds;
mod vision;

