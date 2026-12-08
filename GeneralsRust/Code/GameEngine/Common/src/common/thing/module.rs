////////////////////////////////////////////////////////////////////////////////
//																			//
//  (c) 2001-2003 Electronic Arts Inc.										//
//																			//
////////////////////////////////////////////////////////////////////////////////

//! Module system for objects and drawables
//! These are class instances that we can assign to objects, drawables, and things
//! to contain data and code for specific events, or just to hold data

use super::ai_update_data::AIUpdateModuleData;
pub use crate::common::rts::NameKeyType;
use crate::common::{
    ascii_string::AsciiString,
    game_common::{AiCommandType, CommandSourceType},
    ini::ini_fx_list::fx_list_obj_runtime,
    system::upgrade::{
        ObjectCreationUpgradeDefinition, UpgradeCenter, UpgradeTemplate, get_upgrade_center,
    },
    system::{Snapshotable, Xfer, build_assistant::ObjectID},
};
use std::{
    any::Any,
    collections::HashMap,
    sync::{Arc, OnceLock, RwLock},
};

/// Time of day enumeration for asset preloading
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeOfDay {
    Morning,
    Afternoon,
    Evening,
    Night,
}

/// Static game LOD level, ordered as in C++ GameLODManager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StaticGameLodLevel {
    Unknown = -1,
    Low = 0,
    Medium = 1,
    High = 2,
    Custom = 3,
}

/// Module type enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleType {
    Behavior = 0,
    Draw = 1,
    ClientUpdate = 2,
}

impl ModuleType {
    pub const FIRST_DRAWABLE_MODULE_TYPE: ModuleType = ModuleType::Draw;
    pub const LAST_DRAWABLE_MODULE_TYPE: ModuleType = ModuleType::ClientUpdate;
    pub const NUM_MODULE_TYPES: usize = 3;
    pub const NUM_DRAWABLE_MODULE_TYPES: usize = 2;
}

/// Module interface type flags
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleInterfaceType(pub u32);

impl ModuleInterfaceType {
    pub const NONE: ModuleInterfaceType = ModuleInterfaceType(0x00000000);
    pub const UPDATE: ModuleInterfaceType = ModuleInterfaceType(0x00000001);
    pub const DIE: ModuleInterfaceType = ModuleInterfaceType(0x00000002);
    pub const DAMAGE: ModuleInterfaceType = ModuleInterfaceType(0x00000004);
    pub const CREATE: ModuleInterfaceType = ModuleInterfaceType(0x00000008);
    pub const COLLIDE: ModuleInterfaceType = ModuleInterfaceType(0x00000010);
    pub const BODY: ModuleInterfaceType = ModuleInterfaceType(0x00000020);
    pub const CONTAIN: ModuleInterfaceType = ModuleInterfaceType(0x00000040);
    pub const UPGRADE: ModuleInterfaceType = ModuleInterfaceType(0x00000080);
    pub const SPECIAL_POWER: ModuleInterfaceType = ModuleInterfaceType(0x00000100);
    pub const DESTROY: ModuleInterfaceType = ModuleInterfaceType(0x00000200);
    pub const DRAW: ModuleInterfaceType = ModuleInterfaceType(0x00000400);
    pub const CLIENT_UPDATE: ModuleInterfaceType = ModuleInterfaceType(0x00000800);
}

impl std::ops::BitOr for ModuleInterfaceType {
    type Output = ModuleInterfaceType;

    fn bitor(self, rhs: ModuleInterfaceType) -> Self::Output {
        ModuleInterfaceType(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for ModuleInterfaceType {
    fn bitor_assign(&mut self, rhs: ModuleInterfaceType) {
        self.0 |= rhs.0;
    }
}

/// Object-safe cloning used when an admitted content owner forks a session.
pub trait ModuleDataClone {
    fn clone_module_data(&self) -> Box<dyn ModuleData>;
    fn clone_module_data_into(&self, target: &mut dyn ModuleData);
}

impl<T: ModuleData + Clone> ModuleDataClone for T {
    fn clone_module_data(&self) -> Box<dyn ModuleData> {
        Box::new(self.clone())
    }

    fn clone_module_data_into(&self, target: &mut dyn ModuleData) {
        let target: &mut dyn Any = target;
        target
            .downcast_mut::<T>()
            .expect("transactional module data type changed")
            .clone_from(self);
    }
}

/// Base trait for data read from INI files for modules
pub trait ModuleData: Snapshotable + ModuleDataClone + Send + Sync + std::fmt::Debug + Any {
    fn set_module_tag_name_key(&mut self, key: NameKeyType);
    fn get_module_tag_name_key(&self) -> NameKeyType;
    fn is_ai_module_data(&self) -> bool {
        false
    }

    /// The shared authored fields for a plain or derived AI module.
    fn ai_update_data(&self) -> Option<&AIUpdateModuleData> {
        None
    }

    /// The fields targeted by top-level Object.ini locomotor declarations.
    fn ai_update_data_mut(&mut self) -> Option<&mut AIUpdateModuleData> {
        None
    }

    // For W3D model compatibility (hack)
    fn get_as_w3d_model_draw_module_data(&self) -> Option<&dyn std::any::Any> {
        None
    }
    fn get_as_w3d_tree_draw_module_data(&self) -> Option<&dyn std::any::Any> {
        None
    }
    fn get_object_creation_upgrade_definition(&self) -> Option<&ObjectCreationUpgradeDefinition> {
        None
    }
    fn get_special_power_completion_template(&self) -> Option<&str> {
        None
    }
    fn get_beacon_client_update_config(&self) -> Option<BeaconClientUpdateConfig> {
        None
    }
    fn get_radar_update_config(&self) -> Option<RadarUpdateConfig> {
        None
    }
    fn get_active_shroud_upgrade_config(&self) -> Option<ActiveShroudUpgradeConfig> {
        None
    }
    fn get_radar_upgrade_config(&self) -> Option<RadarUpgradeConfig> {
        None
    }
    fn get_dynamic_shroud_clearing_range_update_config(
        &self,
    ) -> Option<DynamicShroudClearingRangeUpdateConfig> {
        None
    }
    fn get_shroud_crate_collide_config(&self) -> Option<ShroudCrateCollideConfig> {
        None
    }
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        StaticGameLodLevel::Low
    }

    fn as_any(&self) -> &dyn Any;

    /// Captured INI body field (module-local). Default: none.
    fn get_ini_field(&self, _key: &str) -> Option<&str> {
        None
    }

    fn get_ini_real(&self, key: &str) -> Option<f32> {
        self.get_ini_field(key)?.parse().ok()
    }

    fn get_ini_int(&self, key: &str) -> Option<i32> {
        self.get_ini_field(key)?.parse().ok()
    }
}

/// Shared identity of one module-data definition. Readers hold a guard for
/// the duration of their borrow; snapshot loading takes the exclusive guard.
#[derive(Debug)]
struct ModuleDataState {
    data: Box<dyn ModuleData>,
    dirty: bool,
}

#[derive(Clone, Debug)]
pub struct ModuleDataHandle(Arc<parking_lot::RwLock<ModuleDataState>>);

impl ModuleDataHandle {
    pub fn new<T: ModuleData>(data: T) -> Self {
        Self::from_box(Box::new(data))
    }

    pub fn from_box(data: Box<dyn ModuleData>) -> Self {
        Self(Arc::new(parking_lot::RwLock::new(ModuleDataState {
            data,
            dirty: false,
        })))
    }

    pub fn read(&self) -> ModuleDataGuard<'_> {
        ModuleDataGuard(parking_lot::RwLockReadGuard::map(self.0.read(), |state| {
            state.data.as_ref()
        }))
    }

    pub fn write(&self) -> parking_lot::MappedRwLockWriteGuard<'_, dyn ModuleData> {
        let mut state = self.0.write();
        state.dirty = true;
        parking_lot::RwLockWriteGuard::map(state, |state| state.data.as_mut())
    }

    /// Tests the actual allocation type, rather than a delegated `as_any` view.
    pub fn is<T: Any>(&self) -> bool {
        let data = self.read();
        let any: &dyn Any = &*data;
        any.is::<T>()
    }

    pub fn ptr_eq(a: &Self, b: &Self) -> bool {
        Arc::ptr_eq(&a.0, &b.0)
    }
}

/// Shared data borrow with downcasts forwarded to the definition rather than
/// to the guard itself. This also avoids blanket `Any` implementations
/// requiring the guard's borrow to be `'static`.
pub struct ModuleDataGuard<'a>(parking_lot::MappedRwLockReadGuard<'a, dyn ModuleData>);

impl<'a> ModuleDataGuard<'a> {
    pub fn as_any(&self) -> &dyn Any {
        ModuleData::as_any(&*self.0)
    }

    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.as_any().downcast_ref::<T>()
    }

    /// Keep the data borrow alive while exposing a typed definition.
    pub fn into_downcast<T: 'static>(self) -> Option<parking_lot::MappedRwLockReadGuard<'a, T>> {
        parking_lot::MappedRwLockReadGuard::try_map(self.0, |data| {
            ModuleData::as_any(data).downcast_ref::<T>()
        })
        .ok()
    }

    /// Conditionally project a definition while retaining its shared guard.
    pub fn try_map<T: ?Sized>(
        guard: Self,
        project: impl FnOnce(&dyn ModuleData) -> Option<&T>,
    ) -> Option<parking_lot::MappedRwLockReadGuard<'a, T>> {
        parking_lot::MappedRwLockReadGuard::try_map(guard.0, project).ok()
    }

    pub fn map<T: ?Sized>(
        guard: Self,
        project: impl FnOnce(&dyn ModuleData) -> &T,
    ) -> parking_lot::MappedRwLockReadGuard<'a, T> {
        parking_lot::MappedRwLockReadGuard::map(guard.0, project)
    }
}

impl std::ops::Deref for ModuleDataGuard<'_> {
    type Target = dyn ModuleData;

    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

/// Preserves alias identity while copying definitions into a new session.
#[derive(Default)]
pub struct ModuleDataRemap {
    entries: HashMap<usize, (ModuleDataHandle, ModuleDataHandle)>,
    reverse: Option<HashMap<usize, ModuleDataHandle>>,
}

impl ModuleDataRemap {
    /// A transaction tracks reverse mappings and changes to its private copies.
    pub fn transaction_fork() -> Self {
        Self {
            entries: HashMap::new(),
            reverse: Some(HashMap::new()),
        }
    }

    pub fn remap(&mut self, source: &ModuleDataHandle) -> ModuleDataHandle {
        let key = Arc::as_ptr(&source.0) as usize;
        if let Some((_, target)) = self.entries.get(&key) {
            return target.clone();
        }
        let target = ModuleDataHandle::from_box(source.read().clone_module_data());
        if let Some(reverse) = &mut self.reverse {
            reverse.insert(Arc::as_ptr(&target.0) as usize, source.clone());
        }
        self.entries.insert(key, (source.clone(), target.clone()));
        target
    }

    /// Resolve a private transaction copy to its original identity.
    pub fn restore(&self, handle: &ModuleDataHandle) -> ModuleDataHandle {
        self.reverse
            .as_ref()
            .and_then(|reverse| reverse.get(&(Arc::as_ptr(&handle.0) as usize)))
            .cloned()
            .unwrap_or_else(|| handle.clone())
    }

    /// Publish only definitions modified by a successful transaction.
    pub fn commit(self) {
        for (source, target) in self.entries.into_values() {
            let target = target.0.read();
            if target.dirty {
                let mut source = source.0.write();
                target.data.clone_module_data_into(source.data.as_mut());
                source.dirty = true;
            }
        }
    }
}

/// A typed, live projection of a definition, including embedded base data.
/// The projection is applied while the root handle's read guard is held.
pub struct ModuleDataView<T: ?Sized + 'static> {
    handle: ModuleDataHandle,
    project: for<'a> fn(&'a dyn ModuleData) -> &'a T,
}

impl<T: ?Sized + 'static> Clone for ModuleDataView<T> {
    fn clone(&self) -> Self {
        Self {
            handle: self.handle.clone(),
            project: self.project,
        }
    }
}

impl<T: ?Sized + 'static> std::fmt::Debug for ModuleDataView<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ModuleDataView")
            .field("handle", &self.handle)
            .finish()
    }
}

impl<T: ?Sized + 'static> ModuleDataView<T> {
    pub fn new(handle: ModuleDataHandle, project: for<'a> fn(&'a dyn ModuleData) -> &'a T) -> Self {
        Self { handle, project }
    }

    pub fn read(&self) -> parking_lot::MappedRwLockReadGuard<'_, T> {
        ModuleDataGuard::map(self.handle.read(), self.project)
    }

    pub fn handle(&self) -> &ModuleDataHandle {
        &self.handle
    }
}

/// A module-data read, either guarded shared data or an existing immutable
/// value owned directly by a module.
pub enum ModuleDataRead<'a> {
    Shared(ModuleDataGuard<'a>),
    Borrowed(&'a dyn ModuleData),
}

impl<'a> ModuleDataRead<'a> {
    pub fn shared(data: &'a ModuleDataHandle) -> Self {
        Self::Shared(data.read())
    }

    pub fn borrowed(data: &'a dyn ModuleData) -> Self {
        Self::Borrowed(data)
    }

    pub fn as_any(&self) -> &dyn Any {
        ModuleData::as_any(&**self)
    }

    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.as_any().downcast_ref::<T>()
    }
}

impl std::ops::Deref for ModuleDataRead<'_> {
    type Target = dyn ModuleData;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Shared(data) => &**data,
            Self::Borrowed(data) => *data,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeaconClientUpdateConfig {
    pub frames_between_radar_pulses: u32,
    pub radar_pulse_duration: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadarUpdateConfig {
    pub radar_extend_time: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveShroudUpgradeConfig {
    pub new_shroud_range: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadarUpgradeConfig {
    pub is_disable_proof: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DynamicShroudClearingRangeUpdateConfig {
    pub shrink_delay: u32,
    pub shrink_time: u32,
    pub grow_delay: u32,
    pub grow_time: u32,
    pub final_vision: f32,
    pub change_interval: u32,
    pub grow_interval: u32,
    pub do_spy_sat_fx: bool,
    pub grid_decal_template: RadiusDecalTemplateConfig,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RadiusDecalTemplateConfig {
    pub radius: f32,
    pub opacity: f32,
    pub color: u32,
    pub texture_name: String,
    pub shadow_type: u32,
    pub min_opacity: f32,
    pub max_opacity: f32,
    pub opacity_throb_time: u32,
    pub only_visible_to_owning_player: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShroudCrateCollideConfig {
    pub required_kind_of: u64,
    pub forbidden_kind_of: u64,
    pub is_forbid_owner_player: bool,
    pub is_building_pickup: bool,
    pub is_human_only_pickup: bool,
    pub pickup_science: i32,
    pub execute_fx: Option<String>,
    pub execution_animation_template: String,
    pub execute_animation_display_time_seconds: f32,
    pub execute_animation_z_rise_per_second: f32,
    pub execute_animation_fades: bool,
}

impl dyn ModuleData {
    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.as_any().downcast_ref::<T>()
    }

    /// Mutably downcast the actual allocation while holding an exclusive guard.
    pub fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Concrete implementation of ModuleData
#[derive(Debug, Clone)]
pub struct BaseModuleData {
    module_tag_name_key: NameKeyType,
}

impl BaseModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
        }
    }
}

impl ModuleData for BaseModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl Snapshotable for BaseModuleData {
    fn crc(&self, _xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ Module.h:102-104: definition snapshots have no base payload.
        Ok(())
    }

    fn xfer(&mut self, _xfer: &mut dyn Xfer) -> Result<(), String> {
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Fail-closed capture of a module INI body when the factory has no data_proc.
///
/// Stores `key=value` fields so MaxHealth / NumDoorAnimations remain readable
/// without requiring GameLogic typed module data.
#[derive(Debug, Clone)]
pub struct CapturedModuleData {
    module_tag_name_key: NameKeyType,
    fields: HashMap<String, String>,
    raw_body: String,
}

impl CapturedModuleData {
    pub fn new(tag: &str, raw_body: String, fields: HashMap<String, String>) -> Self {
        Self {
            module_tag_name_key: crate::common::name_key_generator::NameKeyGenerator::name_to_key(
                tag,
            ),
            fields,
            raw_body,
        }
    }

    pub fn raw_body(&self) -> &str {
        &self.raw_body
    }

    pub fn field(&self, key: &str) -> Option<&str> {
        if let Some(value) = self.fields.get(key) {
            return Some(value.as_str());
        }
        self.fields
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.raw_body.trim().is_empty()
    }
}

impl ModuleData for CapturedModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn get_ini_field(&self, key: &str) -> Option<&str> {
        self.field(key)
    }
}

impl Snapshotable for CapturedModuleData {
    fn crc(&self, _xfer: &mut dyn Xfer) -> Result<(), String> {
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Common interface for thing modules
/// Create interface for modules that need initialization
pub trait CreateInterface {
    fn on_create(&self);
    fn on_build_complete(&self);
    fn should_do_on_build_complete(&self) -> bool;

    /// Object already borrowed by the create caller (`Object::init_object` /
    /// `Object::on_build_complete`). Common cannot name GameLogic's `Object`,
    /// so the live value is passed as `Any` and downcast at the hook.
    /// Default keeps hooks that do not need the owner on `on_create`.
    fn on_create_with_owner(&self, _owner: &mut dyn Any) {
        self.on_create();
    }

    /// Same owner threading as [`on_create_with_owner`] for build completion.
    fn on_build_complete_with_owner(&self, _owner: &mut dyn Any) {
        self.on_build_complete();
    }
}

pub trait ClientUpdateInterface {
    fn client_update(&mut self) -> bool {
        false
    }

    fn hide_beacon(&mut self) -> bool {
        false
    }
}

pub trait LaserUpdateInterface {
    fn is_dirty(&self) -> bool;
    fn set_dirty(&mut self, dirty: bool);
    fn get_start_pos(&self) -> [f32; 3];
    fn get_end_pos(&self) -> [f32; 3];
    fn get_width_scale(&self) -> f32;
    fn init_laser(
        &mut self,
        parent_id: Option<ObjectID>,
        target_id: Option<ObjectID>,
        start_pos: Option<[f32; 3]>,
        end_pos: Option<[f32; 3]>,
        parent_bone_name: String,
        size_delta_frames: i32,
    );
    fn set_decay_frames(&mut self, decay_frames: u32);
}

/// Consume the C++ W3DLaserDraw dirty-gated update observation.
///
/// W3DLaserDraw.cpp:243-247 clears the update dirty bit before geometry.  The
/// returned tuple is `(start, end, width_scale)`; callers convert it into the
/// renderer-owned input contract without reaching back into the live module.
pub fn consume_laser_update_draw_input(
    update: &mut dyn LaserUpdateInterface,
    self_dirty: bool,
) -> Option<([f32; 3], [f32; 3], f32)> {
    if !update.is_dirty() && !self_dirty {
        return None;
    }
    update.set_dirty(false);
    Some((
        update.get_start_pos(),
        update.get_end_pos(),
        update.get_width_scale(),
    ))
}

pub trait RadarUpdateInterface {
    fn extend_radar(&mut self);
    fn is_radar_active(&self) -> bool;
}

pub trait ProjectileStreamDrawInterface {
    fn projectile_stream_points(&mut self) -> Vec<[f32; 3]>;
}

pub trait BridgeControlInterface {
    fn tower_ids(&self) -> [ObjectID; 4];
    fn remove_scaffolding(&mut self) -> Result<(), String>;
}

pub trait BridgeTowerControlInterface {
    fn bridge_id(&self) -> ObjectID;
    fn set_bridge_id(&mut self, bridge_id: Option<ObjectID>);
    fn set_tower_type_index(&mut self, tower_type_index: usize);
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrainPullInfo {
    pub direction: f32,
    pub speed: f32,
    pub track_distance: f32,
    pub tow_hitch_position: [f32; 3],
    pub most_recent_special_point_handle: u32,
    pub previous_waypoint: u32,
    pub current_waypoint: u32,
}

pub trait TrainControlInterface {
    fn has_ever_been_hitched(&self) -> bool;
    fn get_pulled(&mut self, info: &mut TrainPullInfo);
    fn set_held(&mut self, held: bool);
    fn set_train_wall(&mut self, on: bool);
    fn disembark_passengers(&mut self);
    fn destroy_whole_train_now(&mut self);
}

pub trait CleanupHazardControlInterface {
    fn set_cleanup_area_parameters(&mut self, x: f32, y: f32, z: f32, range: f32);
}

pub trait SupplyWarehouseDockInterface {
    fn boxes_stored(&self) -> i32;
    fn set_cash_value(&mut self, cash_value: i32);
}

pub trait ProductionControlInterface {
    fn can_produce(&self, template_name: &str) -> bool;
    fn is_producing(&self) -> bool;
    fn queue_size(&self) -> usize;
    fn start_production(
        &mut self,
        template_name: String,
        player_id: ObjectID,
    ) -> Result<(), String>;
}

/// Production-queue operations exposed by the exact production-update
/// implementations. This interface uses only value types, so it can live at
/// the same module seam as `Module`; implementors opt in through
/// [`Module::get_production_queue_behavior`].
pub trait ProductionQueueBehavior: Send + Sync {
    fn request_unique_unit_id(&mut self) -> Option<u32>;
    fn queue_unit(
        &mut self,
        template_name: String,
        build_cost: i32,
        build_time: u32,
        player_id: ObjectID,
    ) -> bool;
    fn queue_unit_with_production_id(
        &mut self,
        template_name: String,
        build_cost: i32,
        build_time: u32,
        player_id: ObjectID,
        production_id: u32,
    ) -> bool;
    fn queue_upgrade(
        &mut self,
        upgrade_name: String,
        build_cost: i32,
        build_time: u32,
        player_id: ObjectID,
    ) -> bool;
    fn cancel_upgrade(&mut self, upgrade_name: &str) -> bool;
    fn cancel_unit_by_template_name(&mut self, template_name: &str) -> bool;
    fn cancel_unit_by_production_id(&mut self, production_id: u32) -> bool;
    fn apply_production_enabled(&mut self, enabled: bool) -> bool;
    fn cancel_and_refund_all(&mut self);
}

/// Command forwarding exposed by `FlightDeckBehavior`. All inputs are shared
/// value primitives; the behavior itself remains in GameLogic.
pub trait FlightDeckCommandBehavior: Send + Sync {
    fn ai_do_command(
        &mut self,
        command: AiCommandType,
        position: Option<generals_game_domain::primitives::Coord3D>,
        target: Option<ObjectID>,
        source: CommandSourceType,
    );
}

/// Rally-point control exposed by production-exit behaviors. The coordinate
/// type is the shared game-domain leaf primitive; no GameLogic owner type is
/// needed for this operation.
pub trait ProductionRallyPointBehavior: Send + Sync {
    fn set_production_rally_point(&mut self, pos: &generals_game_domain::primitives::Coord3D);
}

/// Exit door identity used by production exits and containment. This is a
/// value type in C++ (`ExitDoorType`), so it can cross the Common module seam
/// without exposing gameplay owners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitDoorType {
    None,
    NoneAvailable,
    Primary,
    Secondary,
    Emergency,
    Door1,
    Door2,
    Door3,
    Door4,
}

/// Production-exit operations exposed by production exit behaviors. Object
/// identity travels as stable object IDs. The installed production exits that
/// expose this interface do not inspect the legacy borrowed spawner/spawn
/// objects when reserving a door, so that operation is object-free here.
pub trait ProductionExitBehavior: Send + Sync {
    fn can_exit(&self, object_id: ObjectID) -> bool;
    fn exit(&mut self, object_id: ObjectID) -> bool;

    fn get_rally_point(
        &self,
    ) -> Result<
        Option<generals_game_domain::primitives::Coord3D>,
        Box<dyn std::error::Error + Send + Sync>,
    > {
        Ok(None)
    }

    fn get_exit_position(
        &self,
        _exit_position: &mut generals_game_domain::primitives::Coord3D,
    ) -> bool {
        false
    }

    fn get_natural_rally_point(
        &self,
        _rally_point: &mut generals_game_domain::primitives::Coord3D,
        _offset: bool,
    ) -> bool {
        false
    }

    fn reserve_door_for_exit(&mut self) -> ExitDoorType {
        ExitDoorType::None
    }

    fn unreserve_door_for_exit(&mut self, _door: ExitDoorType) {}

    fn exit_object_via_door(
        &mut self,
        _obj_id: ObjectID,
        _door: ExitDoorType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn exit_object_in_a_hurry(
        &mut self,
        _obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn exit_object_by_budding(
        &mut self,
        _obj_id: ObjectID,
        _host_id: Option<ObjectID>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn use_spawn_rally_point(&self) -> bool {
        false
    }

    fn is_exit_busy(&self) -> bool {
        false
    }
}

/// Runway reservation selector used by parking-place behaviors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunwayReservationType {
    Takeoff,
    Landing,
}

/// Parking/runway placement facts (`PPInfo` in C++). All fields are shared
/// coordinate/scalar values, so callers can exchange them across the module
/// seam without borrowing GameLogic objects.
#[derive(Debug, Clone)]
pub struct ParkingPlaceInfo {
    pub parking_space: generals_game_domain::primitives::Coord3D,
    pub parking_orientation: f32,
    pub runway_prep: generals_game_domain::primitives::Coord3D,
    pub runway_start: generals_game_domain::primitives::Coord3D,
    pub runway_end: generals_game_domain::primitives::Coord3D,
    pub runway_exit: generals_game_domain::primitives::Coord3D,
    pub runway_landing_start: generals_game_domain::primitives::Coord3D,
    pub runway_landing_end: generals_game_domain::primitives::Coord3D,
    pub runway_approach: generals_game_domain::primitives::Coord3D,
    pub hangar_internal: generals_game_domain::primitives::Coord3D,
    pub runway_takeoff_dist: f32,
    pub hangar_internal_orient: f32,
}

impl Default for ParkingPlaceInfo {
    fn default() -> Self {
        use generals_game_domain::primitives::CoordOrigin;
        Self {
            parking_space: generals_game_domain::primitives::Coord3D::origin(),
            parking_orientation: 0.0,
            runway_prep: generals_game_domain::primitives::Coord3D::origin(),
            runway_start: generals_game_domain::primitives::Coord3D::origin(),
            runway_end: generals_game_domain::primitives::Coord3D::origin(),
            runway_exit: generals_game_domain::primitives::Coord3D::origin(),
            runway_landing_start: generals_game_domain::primitives::Coord3D::origin(),
            runway_landing_end: generals_game_domain::primitives::Coord3D::origin(),
            runway_approach: generals_game_domain::primitives::Coord3D::origin(),
            hangar_internal: generals_game_domain::primitives::Coord3D::origin(),
            runway_takeoff_dist: 0.0,
            hangar_internal_orient: 0.0,
        }
    }
}

/// Value/object-ID parking-place operations exposed by parking behaviors.
/// `produced_at_helipad` is the exact template fact consumed by the legacy
/// interface. Parked-unit defection is deliberately absent: that operation
/// mutates gameplay objects through a concrete team owner and remains a
/// GameLogic-owned control edge rather than an owner-smuggling Common type.
pub trait ParkingPlaceBehavior: Send + Sync {
    fn should_reserve_door_when_queued(&self, produced_at_helipad: bool) -> bool;
    fn has_available_space_for(&self, produced_at_helipad: bool) -> bool;
    fn has_reserved_space(&self, id: ObjectID) -> bool;
    fn get_space_index(&self, id: ObjectID) -> i32;
    fn reserve_space(
        &mut self,
        id: ObjectID,
        parking_offset: f32,
        info: &mut ParkingPlaceInfo,
    ) -> bool;
    fn release_space(&mut self, id: ObjectID);
    fn reserve_runway(&mut self, id: ObjectID, for_landing: bool) -> bool;
    fn calc_pp_info(&self, id: ObjectID, info: &mut ParkingPlaceInfo);
    fn release_runway(&mut self, id: ObjectID);
    fn get_runway_count(&self) -> i32;
    fn get_runway_reservation(
        &mut self,
        runway: i32,
        reservation_type: RunwayReservationType,
    ) -> ObjectID;
    fn transfer_runway_reservation_to_next_in_line_for_takeoff(&mut self, id: ObjectID);
    fn get_approach_height(&self) -> f32;
    fn get_landing_deck_height_offset(&self) -> f32;
    fn set_healee(&mut self, healee: Option<ObjectID>, add: bool);
    fn kill_all_parked_units(&mut self);
    fn calc_best_parking_assignment(
        &mut self,
        id: ObjectID,
        pos: &mut generals_game_domain::primitives::Coord3D,
        old_index: Option<&mut i32>,
        new_index: Option<&mut i32>,
    ) -> bool;
    fn get_taxi_locations(
        &self,
        id: ObjectID,
    ) -> Option<&Vec<generals_game_domain::primitives::Coord3D>>;
    fn get_creation_locations(
        &self,
        id: ObjectID,
    ) -> Option<&Vec<generals_game_domain::primitives::Coord3D>>;
}

/// Horde membership state exposed by `HordeUpdate`.
pub trait HordeUpdateInterface: Send + Sync {
    fn is_true_horde_member(&self) -> bool {
        false
    }

    fn is_in_horde(&self) -> bool {
        false
    }

    fn is_allowed_nationalism(&self) -> bool {
        true
    }

    fn has_flag(&self) -> bool {
        false
    }
}

/// Power-plant rod control exposed by `PowerPlantUpdate`.
pub trait PowerPlantUpdateInterface: Send + Sync {
    fn extend_rods(&mut self, extend: bool) {
        let _ = extend;
    }
}

/// Railed transport dock operations exposed by `RailedTransportDockUpdate`.
pub trait RailedTransportDockUpdateInterface: Send + Sync {
    fn is_loading_or_unloading(&self) -> bool;
    fn unload_all(&mut self);
    fn unload_single_object(&mut self, obj_id: ObjectID);
}

/// Overcharge control exposed by `OverchargeBehavior`.
pub trait OverchargeBehaviorInterface: Send + Sync {
    fn toggle(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn enable(&mut self, enable: bool) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn is_overcharge_active(&self) -> bool;
}

pub trait ToppleControlInterface {
    fn apply_toppling_force(&mut self, x: f32, y: f32, z: f32, topple_speed: f32, options: u32);
}

pub trait FireSpreadControlInterface {
    fn wake_delay_if_aflame(&mut self, is_aflame: bool) -> Option<u32>;
    fn wake_delay_if_aflame_with_random(
        &mut self,
        _is_aflame: bool,
        _random: &mut dyn crate::common::common_services::LogicRandom,
    ) -> Result<Option<u32>, String> {
        Err("FireSpread supplied delay is not supported by this module".into())
    }
}

pub trait OverchargeControlInterface {
    fn toggle(&mut self) -> Result<(), String>;
}

pub trait CommandButtonHuntControlInterface {
    fn set_command_button(&mut self, button_name: String);
}

pub trait SpawnControlInterface {
    fn closest_slave_id_for_position(&self, pos: [f32; 3]) -> Option<ObjectID>;
}

pub trait DeletionLifetimeInterface {
    /// Return the new absolute wake so the caller can reschedule after this loan.
    fn set_lifetime_range(&mut self, min_lifetime: u32, max_lifetime: u32) -> u32;
}

pub trait LifetimeControlInterface {
    fn die_frame(&self) -> u32;
}

pub trait BoneFxControlInterface {
    fn change_body_damage_state(&mut self, old_state: u32, new_state: u32);
    fn stop_all_bone_fx(&mut self);
}

pub trait ProneControlInterface {
    fn go_prone(&mut self, damage_dealt: i32);
}

pub trait StickyBombControlInterface {
    fn init_sticky_bomb(&mut self, target_id: ObjectID, bomber_id: ObjectID);
    /// C++ script booby trap: perimeter point, then ground snap inside init.
    fn init_sticky_bomb_at(
        &mut self,
        target_id: ObjectID,
        bomber_id: ObjectID,
        _x: f32,
        _y: f32,
        _z: f32,
    ) {
        self.init_sticky_bomb(target_id, bomber_id);
    }
    fn detonate(&mut self);
    fn get_target(&self) -> ObjectID;
    fn set_target_object_id(&mut self, target_id: ObjectID);
    /// C++ `StickyBombUpdate::isTimedBomb` — lifetime timer present.
    fn is_timed_bomb(&self) -> bool;
    /// C++ `StickyBombUpdate::getDetonationFrame`.
    fn get_detonation_frame(&self) -> u32;
}

pub trait OclUpdateControlInterface {
    fn reset_timer(&mut self);
    fn tick_ocl_update(&mut self);
    fn remaining_frames(&mut self) -> u32;
    fn countdown_percent(&mut self) -> f32;
}

pub trait HijackerControlInterface {
    fn configure_hijacked_vehicle(&mut self, target_id: ObjectID);
}

pub trait SpyVisionControlInterface {
    fn set_disabled_until_frame(&mut self, frame: u32);
}

pub trait StealthDetectorControlInterface {
    /// Mutate only this detector. The driving owner applies the returned wake
    /// synchronously after releasing its module borrow (C++ setWakeFrame).
    fn set_sd_enabled(&mut self, enabled: bool, current_frame: u32) -> u32;
}

pub trait StealthDisguiseControlInterface {
    fn set_disguise(
        &mut self,
        identity: Option<generals_game_domain::stealth::DisguiseIdentity>,
        current_frame: u32,
    );
}

pub trait PayloadTargetControlInterface {
    fn set_payload_target_position(&mut self, target: [f32; 3]);
}

/// Narrow supply-truck capability needed while a dock action is already
/// executing with the docker's AI borrowed. This is deliberately smaller than
/// the GameLogic AI runtime: docks may move boxes, but they may not drive AI.
pub trait SupplyTruckDockControl {
    fn lose_one_box(&mut self) -> bool;
    fn gain_one_box(&mut self, remaining_stock: i32) -> bool;
    fn upgraded_supply_boost(&self) -> u32;
}

/// Dock operations exposed by dock-update modules. Object identity travels as
/// stable object IDs; the one re-entrant supply-truck interaction uses the
/// narrow [`SupplyTruckDockControl`] capability instead of exposing GameLogic
/// Object or AI runtime types across the Common module seam.
pub trait DockUpdateInterface: Send + Sync {
    fn is_dock_open(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>>;

    fn supply_warehouse_boxes_stored(&self) -> Option<i32> {
        None
    }

    fn set_dock_open(&mut self, open: bool);

    fn is_clear_to_approach(
        &self,
        _obj_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.is_dock_open()
    }

    fn cancel_dock(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    fn reserve_approach_position(
        &mut self,
        obj_id: ObjectID,
        goal_pos: &mut generals_game_domain::primitives::Coord3D,
        approach_pos: &mut i32,
        airborne: bool,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>>;

    fn advance_approach_position(
        &mut self,
        obj_id: ObjectID,
        goal_pos: &mut generals_game_domain::primitives::Coord3D,
        approach_pos: &mut i32,
        airborne: bool,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>>;

    fn is_clear_to_advance(
        &self,
        obj_id: ObjectID,
        approach_position: i32,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>>;

    fn on_approach_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    fn is_clear_to_enter(
        &self,
        obj_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>>;

    fn get_enter_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut generals_game_domain::primitives::Coord3D,
        airborne: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    fn on_enter_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    fn get_dock_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut generals_game_domain::primitives::Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    fn on_dock_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    fn action(
        &mut self,
        obj_id: ObjectID,
        drone_id: Option<ObjectID>,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>>;

    /// Perform the action while the caller already owns the docker's AI loan.
    /// Implementations that do not need supply-truck state retain the exact
    /// ordinary action behavior through this default.
    fn action_with_supply_truck_control(
        &mut self,
        obj_id: ObjectID,
        drone_id: Option<ObjectID>,
        _supply_truck: Option<&mut dyn SupplyTruckDockControl>,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.action(obj_id, drone_id)
    }

    fn get_exit_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut generals_game_domain::primitives::Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    fn on_exit_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

    fn is_allow_passthrough_type(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>>;

    fn is_rally_point_after_dock_type(
        &self,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>>;

    fn set_dock_crippled(
        &mut self,
        crippled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

pub trait ModuleAny {
    fn module_as_any(&self) -> &dyn Any;
    fn module_as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Any> ModuleAny for T {
    fn module_as_any(&self) -> &dyn Any {
        self
    }
    fn module_as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

pub trait Module: ModuleAny + Snapshotable + Send + Sync + Any {
    /// Check an infallible create-proc's result before the factory exposes it.
    /// Successful modules need no extra state. Adapters for a failed constructor
    /// retain its error instead of presenting an unusable module as initialized.
    fn validate_initialization(&self) -> Result<(), String> {
        Ok(())
    }

    fn as_any(&self) -> &dyn Any {
        ModuleAny::module_as_any(self)
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        ModuleAny::module_as_any_mut(self)
    }

    /// Type-erased cast token provided by DrawModule implementations so crates
    /// above `Common` can recover `&dyn DrawModule` / `&mut dyn DrawModule`
    /// without enumerating concrete draw types.
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        None
    }

    fn get_module_name_key(&self) -> NameKeyType {
        log::error!(
            "Module::get_module_name_key fell back to 0 for {}",
            std::any::type_name::<Self>()
        );
        0
    }
    /// Resolve the class in the explicit receiving namespace at the query phase.
    /// Unknown compatibility implementations are not valid owned class queries.
    fn get_module_name_key_with_namespace(
        &self,
        _keys: &mut crate::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        crate::common::name_key_generator::NAMEKEY_INVALID
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.get_module_data().get_module_tag_name_key()
    }

    /// Called after all modules for a given Thing are created
    fn on_object_created(&mut self) {}

    /// Called whenever a drawable is bound to the object
    fn on_drawable_bound_to_object(&mut self) {}

    /// Preload any assets for this time of day
    fn preload_assets(&mut self, _time_of_day: TimeOfDay) {}

    /// Called on all modules before deletion
    fn on_delete(&mut self) {}

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        static FALLBACK_MODULE_DATA: OnceLock<BaseModuleData> = OnceLock::new();
        log::error!(
            "Module::get_module_data fell back to BaseModuleData for {}",
            std::any::type_name::<Self>()
        );
        ModuleDataRead::borrowed(FALLBACK_MODULE_DATA.get_or_init(BaseModuleData::new))
    }

    /// Get create interface if this module supports creation
    fn get_create_interface(&self) -> Option<&dyn CreateInterface> {
        None
    }

    fn get_client_update_interface(&mut self) -> Option<&mut dyn ClientUpdateInterface> {
        None
    }

    fn get_laser_update_interface(&mut self) -> Option<&mut dyn LaserUpdateInterface> {
        None
    }

    fn get_radar_update_interface(&mut self) -> Option<&mut dyn RadarUpdateInterface> {
        None
    }

    fn get_projectile_stream_draw_interface(
        &mut self,
    ) -> Option<&mut dyn ProjectileStreamDrawInterface> {
        None
    }

    fn get_bridge_control_interface(&mut self) -> Option<&mut dyn BridgeControlInterface> {
        None
    }

    fn get_bridge_tower_control_interface(
        &mut self,
    ) -> Option<&mut dyn BridgeTowerControlInterface> {
        None
    }

    fn get_train_control_interface(&mut self) -> Option<&mut dyn TrainControlInterface> {
        None
    }

    fn get_cleanup_hazard_control_interface(
        &mut self,
    ) -> Option<&mut dyn CleanupHazardControlInterface> {
        None
    }

    fn get_supply_warehouse_dock_interface(
        &mut self,
    ) -> Option<&mut dyn SupplyWarehouseDockInterface> {
        None
    }

    fn get_deletion_lifetime_interface(&mut self) -> Option<&mut dyn DeletionLifetimeInterface> {
        None
    }

    fn get_lifetime_control_interface(&mut self) -> Option<&mut dyn LifetimeControlInterface> {
        None
    }

    fn get_bone_fx_control_interface(&mut self) -> Option<&mut dyn BoneFxControlInterface> {
        None
    }

    fn get_prone_control_interface(&mut self) -> Option<&mut dyn ProneControlInterface> {
        None
    }

    fn get_sticky_bomb_control_interface(&mut self) -> Option<&mut dyn StickyBombControlInterface> {
        None
    }

    fn get_ocl_update_control_interface(&mut self) -> Option<&mut dyn OclUpdateControlInterface> {
        None
    }

    fn get_hijacker_control_interface(&mut self) -> Option<&mut dyn HijackerControlInterface> {
        None
    }

    fn get_spy_vision_control_interface(&mut self) -> Option<&mut dyn SpyVisionControlInterface> {
        None
    }

    fn get_stealth_detector_control_interface(
        &mut self,
    ) -> Option<&mut dyn StealthDetectorControlInterface> {
        None
    }

    fn get_stealth_disguise_control_interface(
        &mut self,
    ) -> Option<&mut dyn StealthDisguiseControlInterface> {
        None
    }

    fn get_payload_target_control_interface(
        &mut self,
    ) -> Option<&mut dyn PayloadTargetControlInterface> {
        None
    }

    fn get_production_control_interface(&mut self) -> Option<&mut dyn ProductionControlInterface> {
        None
    }

    /// Typed accessor for production-queue behavior (C++
    /// `BehaviorModule::getProductionUpdateInterface` for the queue operations
    /// that do not require GameLogic owner types). Only production-update
    /// modules override this; the default is the same no-interface result as
    /// C++'s null interface query.
    fn get_production_queue_behavior(&mut self) -> Option<&mut dyn ProductionQueueBehavior> {
        None
    }

    fn get_production_rally_point_behavior(
        &mut self,
    ) -> Option<&mut dyn ProductionRallyPointBehavior> {
        None
    }

    /// Typed accessor for production-exit control. Only production exit
    /// implementations override this; object identity remains ObjectID-based.
    fn get_production_exit_behavior(&mut self) -> Option<&mut dyn ProductionExitBehavior> {
        None
    }

    /// Typed accessor for value/object-ID parking-place control. Owner-coupled
    /// parked-unit defection is intentionally not part of this Common seam.
    fn get_parking_place_behavior(&mut self) -> Option<&mut dyn ParkingPlaceBehavior> {
        None
    }

    fn get_flight_deck_command_behavior(&mut self) -> Option<&mut dyn FlightDeckCommandBehavior> {
        None
    }

    fn get_horde_update_interface(&mut self) -> Option<&mut dyn HordeUpdateInterface> {
        None
    }

    fn get_power_plant_update_interface(&mut self) -> Option<&mut dyn PowerPlantUpdateInterface> {
        None
    }

    fn get_overcharge_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn OverchargeBehaviorInterface> {
        None
    }

    fn get_dock_update_interface(&mut self) -> Option<&mut dyn DockUpdateInterface> {
        None
    }

    fn get_railed_transport_dock_update_interface(
        &mut self,
    ) -> Option<&mut dyn RailedTransportDockUpdateInterface> {
        None
    }

    fn get_topple_control_interface(&mut self) -> Option<&mut dyn ToppleControlInterface> {
        None
    }

    fn get_fire_spread_control_interface(&mut self) -> Option<&mut dyn FireSpreadControlInterface> {
        None
    }

    fn get_overcharge_control_interface(&mut self) -> Option<&mut dyn OverchargeControlInterface> {
        None
    }

    fn get_command_button_hunt_control_interface(
        &mut self,
    ) -> Option<&mut dyn CommandButtonHuntControlInterface> {
        None
    }

    fn get_spawn_control_interface(&mut self) -> Option<&mut dyn SpawnControlInterface> {
        None
    }

    /// Typed accessor for the per-frame update interface (C++
    /// `Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`).
    ///
    /// Modules that implement per-frame updates override this to return their
    /// update interface; everything else keeps the `None` default, which maps
    /// 1:1 onto the previous "no update dispatcher for this module" behaviour.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn crate::common::thing::update_module::UpdateModuleInterface> {
        None
    }

    /// Typed accessor for the *sleepy* update interface — the subset of update
    /// modules that participate in disabled-state filtering and phase picking
    /// (`UpdateModule::getDisabledTypesToProcess` /
    /// `UpdateModule::getUpdatePhase` in C++).
    ///
    /// Kept separate from [`Module::get_update_module_interface`] because the
    /// port only registers part of the update-module set for those two queries;
    /// overriding this for the full set would change which modules wake while
    /// their object is disabled. See `ModuleUpdateProxy` in the game-logic
    /// crate for the two consumers.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn crate::common::thing::update_module::UpdateModuleInterface> {
        None
    }

    /// Sleepy-update dispatch for wrappers whose inner behavior sits behind a
    /// shared lock and therefore cannot hand out a
    /// `&mut dyn UpdateModuleInterface` (C++ PropagandaCenterBehavior owns its
    /// behavior through a `Mutex`). Consulted only after
    /// [`Module::get_update_module_interface`] returns `None`.
    fn update_module_behind_shared_lock(
        &mut self,
    ) -> Option<crate::common::thing::update_module::UpdateSleepTime> {
        None
    }

    /// Typed accessor for the update module's first wake frame (C++
    /// `UpdateModule` modules that arm themselves at creation report it here).
    /// `None` keeps the previous "this module does not arm a wake frame"
    /// behaviour, so the sleepy-update queue keeps treating those modules as
    /// frame 0.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        None
    }

    /// Record the canonical scheduler deadline in modules that serialize it.
    fn record_scheduled_wake(
        &mut self,
        _frame: u32,
        _phase: super::update_module::SleepyUpdatePhase,
    ) {
    }
}

/// Base module implementation
pub struct BaseModule {
    module_data: ModuleDataHandle,
    module_name_key: NameKeyType,
}

impl BaseModule {
    pub fn new(module_data: ModuleDataHandle, module_name_key: NameKeyType) -> Self {
        Self {
            module_data,
            module_name_key,
        }
    }
}

impl Module for BaseModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }
}

impl Snapshotable for BaseModule {
    fn crc(&self, _xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ BaseModule::crc() is intentionally empty
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ Module.cpp lines 68-76: version only
        const CURRENT_VERSION: u8 = 1;
        let mut version = CURRENT_VERSION;
        xfer.xfer_version(&mut version, CURRENT_VERSION)
            .map_err(|e| format!("BaseModule::xfer version failed: {}", e))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Forward declarations for game object types
pub trait Object: Send + Sync {
    /// Get the unique identifier for this object.
    fn get_object_id(&self) -> ObjectID {
        0
    }

    /// Get all behavior modules for this object
    fn get_behavior_modules(&self) -> Vec<Arc<dyn Module>> {
        Vec::new() // Default empty implementation
    }

    /// Initialize the object
    fn init_object(&self) {
        // Default empty implementation
    }

    /// Try to upgrade into a concrete object handle if available.
    fn upgrade_handle(&self) -> Option<Arc<RwLock<dyn Object>>> {
        None
    }

    /// Remove an upgrade from the object.
    fn remove_upgrade(&self, _upgrade_template: Option<&UpgradeTemplate>) {}
}

pub trait Drawable: Send + Sync {
    fn get_drawable_id(&self) -> u32 {
        0
    }
}

pub trait Thing: std::fmt::Debug + Send + Sync + Any {
    fn as_object(&self) -> Option<&dyn Object> {
        None
    }
    fn as_drawable(&self) -> Option<&dyn Drawable> {
        None
    }

    fn get_production_cost_change_percent(&self, _template_name: &str) -> f32 {
        0.0
    }

    fn get_production_time_change_percent(&self, _template_name: &str) -> f32 {
        0.0
    }

    fn get_production_cost_change_based_on_kind_of(&self, _kind_of: u64) -> f32 {
        1.0
    }

    fn get_build_cost_handicap(
        &self,
        _template: &crate::common::thing::thing_template::ThingTemplate,
    ) -> f32 {
        1.0
    }

    fn get_build_time_handicap(
        &self,
        _template: &crate::common::thing::thing_template::ThingTemplate,
    ) -> f32 {
        1.0
    }

    fn get_energy_supply_ratio(&self) -> f32 {
        1.0
    }

    fn builds_instantly_for_debug(&self) -> bool {
        false
    }

    fn count_equivalent_build_facilities(
        &self,
        _template: &crate::common::thing::thing_template::ThingTemplate,
    ) -> i32 {
        0
    }
}

pub trait Player: Send + Sync {
    // Player-specific methods would be defined here
}

/// Module interface specific for Objects
pub trait ObjectModule: Module {
    fn on_capture(&mut self, _old_owner: Option<&dyn Player>, _new_owner: Option<&dyn Player>) {}
    fn on_disabled_edge(&mut self, _now_disabled: bool) {}

    fn get_object(&self) -> Option<&dyn Object>;
}

/// Object module implementation
pub struct BaseObjectModule {
    base: BaseModule,
    object: Option<Arc<dyn Object>>,
}

impl BaseObjectModule {
    pub fn new(
        module_data: ModuleDataHandle,
        module_name_key: NameKeyType,
        object: Option<Arc<dyn Object>>,
    ) -> Self {
        Self {
            base: BaseModule::new(module_data, module_name_key),
            object,
        }
    }
}

impl Module for BaseObjectModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.base.get_module_name_key()
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        self.base.get_module_data()
    }
}

impl ObjectModule for BaseObjectModule {
    fn get_object(&self) -> Option<&dyn Object> {
        self.object.as_ref().map(|o| &**o)
    }
}

impl Snapshotable for BaseObjectModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ ObjectModule::xfer writes its own version before extending Module::xfer.
        const CURRENT_VERSION: u8 = 1;
        let mut version = CURRENT_VERSION;
        xfer.xfer_version(&mut version, CURRENT_VERSION)
            .map_err(|e| format!("BaseObjectModule::xfer version failed: {}", e))?;
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

/// Module interface specific for Drawables
pub trait DrawableModule: Module {
    fn get_drawable(&self) -> Option<&dyn Drawable>;
}

/// Drawable module implementation
pub struct BaseDrawableModule {
    base: BaseModule,
    drawable: Option<Arc<dyn Drawable>>,
}

impl BaseDrawableModule {
    pub fn new(
        module_data: ModuleDataHandle,
        module_name_key: NameKeyType,
        drawable: Option<Arc<dyn Drawable>>,
    ) -> Self {
        Self {
            base: BaseModule::new(module_data, module_name_key),
            drawable,
        }
    }
}

impl Module for BaseDrawableModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.base.get_module_name_key()
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        self.base.get_module_data()
    }
}

impl DrawableModule for BaseDrawableModule {
    fn get_drawable(&self) -> Option<&dyn Drawable> {
        self.drawable.as_ref().map(|d| &**d)
    }
}

impl Snapshotable for BaseDrawableModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ DrawableModule::xfer writes its own version before extending Module::xfer.
        const CURRENT_VERSION: u8 = 1;
        let mut version = CURRENT_VERSION;
        xfer.xfer_version(&mut version, CURRENT_VERSION)
            .map_err(|e| format!("BaseDrawableModule::xfer version failed: {}", e))?;
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

/// Upgrade processing data
#[derive(Debug, Clone)]
pub struct UpgradeMuxData {
    fx_list_upgrade: Option<Arc<dyn std::any::Any + Send + Sync>>, // FXList pointer
    removal_upgrade_names: Vec<AsciiString>,
    trigger_upgrade_names: Vec<AsciiString>,
    activation_upgrade_names: Vec<AsciiString>,
    conflicting_upgrade_names: Vec<AsciiString>,
    activation_mask: u128,  // UpgradeMaskType
    conflicting_mask: u128, // UpgradeMaskType
    requires_all_triggers: bool,
}

impl UpgradeMuxData {
    pub fn new() -> Self {
        Self {
            fx_list_upgrade: None,
            removal_upgrade_names: Vec::new(),
            trigger_upgrade_names: Vec::new(),
            activation_upgrade_names: Vec::new(),
            conflicting_upgrade_names: Vec::new(),
            activation_mask: 0,
            conflicting_mask: 0,
            requires_all_triggers: false,
        }
    }

    pub fn perform_upgrade_fx(&self, obj: &dyn Object) {
        // C++ `UpgradeMuxData::performUpgradeFX` (Module.cpp:217-223):
        // if (m_fxListUpgrade) FXList::doFXObj(m_fxListUpgrade, obj);
        let Some(fx) = &self.fx_list_upgrade else {
            return;
        };
        let Some(name) = fx.downcast_ref::<AsciiString>() else {
            return;
        };
        if name.is_empty() || name.as_str().eq_ignore_ascii_case("None") {
            return;
        }
        let primary_id = {
            let id = obj.get_object_id();
            if id == 0 { None } else { Some(id) }
        };
        // Prefer the registered GameClient FXList runner (full nugget set).
        if let Some(runtime) = fx_list_obj_runtime() {
            if runtime.do_fx_obj(name.as_str(), primary_id, None) {
                return;
            }
        }
        #[cfg(test)]
        {
            let fx_list = crate::common::ini::ini_fx_list::get_fx_list_store()
                .find_fx_list(name.as_str())
                .cloned();
            if let Some(fx_list) = fx_list {
                fx_list.do_fx_obj(primary_id, None);
            }
        }
    }

    pub fn mux_data_process_upgrade_removal(&self, obj: &dyn Object) {
        if self.removal_upgrade_names.is_empty() {
            return;
        }

        let upgrade_center = get_upgrade_center();
        let upgrade_center = upgrade_center.read().expect("UpgradeCenter poisoned");
        {
            for upgrade_name in &self.removal_upgrade_names {
                let lookup_name =
                    crate::common::ascii_string::AsciiString::from(upgrade_name.as_str());
                let the_template = if lookup_name.is_empty() || lookup_name.is_none() {
                    None
                } else {
                    upgrade_center.find_upgrade(lookup_name.as_str())
                };

                if the_template.is_none() && !lookup_name.is_empty() && !lookup_name.is_none() {
                    panic!(
                        "An upgrade module references {}, which is not an Upgrade",
                        lookup_name.as_str()
                    );
                }

                obj.remove_upgrade(the_template.as_deref());
            }
        }
    }

    pub fn is_triggered_by(&self, upgrade: &str) -> bool {
        for trigger in &self.trigger_upgrade_names {
            if trigger.to_lowercase() == upgrade.to_lowercase() {
                return true;
            }
        }
        false
    }

    pub fn get_upgrade_activation_masks(&mut self) -> (u128, u128) {
        if !self.activation_upgrade_names.is_empty() || !self.conflicting_upgrade_names.is_empty() {
            let activation_upgrade_names = self.activation_upgrade_names.clone();
            let conflicting_upgrade_names = self.conflicting_upgrade_names.clone();

            let upgrade_center = get_upgrade_center();
            let upgrade_center = upgrade_center.read().expect("UpgradeCenter poisoned");

            self.activation_mask = Self::resolve_upgrade_mask(
                &upgrade_center,
                &activation_upgrade_names,
                "activation",
            );
            self.conflicting_mask = Self::resolve_upgrade_mask(
                &upgrade_center,
                &conflicting_upgrade_names,
                "conflicting",
            );

            self.trigger_upgrade_names = activation_upgrade_names;
            self.activation_upgrade_names.clear();
            self.conflicting_upgrade_names.clear();
        }

        (self.activation_mask, self.conflicting_mask)
    }

    fn resolve_upgrade_mask(
        upgrade_center: &UpgradeCenter,
        upgrade_names: &[AsciiString],
        mask_kind: &str,
    ) -> u128 {
        let mut mask = 0u128;

        for upgrade_name in upgrade_names {
            let the_template = upgrade_center.find_upgrade(upgrade_name.as_str());
            if let Some(template) = the_template {
                mask |= template.get_mask().bits();
            } else if !upgrade_name.is_empty() && !upgrade_name.is_none() {
                panic!(
                    "An upgrade module references {} as a {} upgrade, which is not an Upgrade",
                    upgrade_name.as_str(),
                    mask_kind
                );
            }
        }

        mask
    }

    pub fn requires_all_triggers(&self) -> bool {
        self.requires_all_triggers
    }

    #[allow(dead_code)] // C++ API parity: ModuleData setter
    pub fn set_requires_all_triggers(&mut self, value: bool) {
        self.requires_all_triggers = value;
    }

    pub fn add_activation_upgrade_name(&mut self, name: AsciiString) {
        self.activation_upgrade_names.push(name);
    }

    pub fn add_conflicting_upgrade_name(&mut self, name: AsciiString) {
        self.conflicting_upgrade_names.push(name);
    }

    pub fn add_removal_upgrade_name(&mut self, name: AsciiString) {
        self.removal_upgrade_names.push(name);
    }

    pub fn set_fx_list_upgrade_name(&mut self, name: AsciiString) {
        if name.is_empty() || name.as_str().eq_ignore_ascii_case("None") {
            self.fx_list_upgrade = None;
        } else {
            self.fx_list_upgrade = Some(Arc::new(name));
        }
    }

    pub fn activation_upgrade_names(&self) -> &[AsciiString] {
        &self.activation_upgrade_names
    }

    pub fn conflicting_upgrade_names(&self) -> &[AsciiString] {
        &self.conflicting_upgrade_names
    }

    pub fn trigger_upgrade_names(&self) -> &[AsciiString] {
        &self.trigger_upgrade_names
    }

    pub fn removal_upgrade_names(&self) -> &[AsciiString] {
        &self.removal_upgrade_names
    }
}

#[cfg(test)]
#[path = "definition_snapshot_tests.rs"]
mod definition_snapshot_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::system::upgrade::{get_upgrade_center, initialize_upgrade_center};
    use crate::common::system::xfer_save::XferSave;
    use std::io::Cursor;

    fn xfer_bytes<T: Snapshotable>(snapshot: &mut T) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let cursor = Cursor::new(&mut bytes);
            let mut xfer = XferSave::new(cursor, 0);
            snapshot.xfer(&mut xfer).unwrap();
        }
        bytes
    }

    struct LaserProbe {
        dirty: bool,
    }

    impl LaserUpdateInterface for LaserProbe {
        fn is_dirty(&self) -> bool {
            self.dirty
        }
        fn set_dirty(&mut self, dirty: bool) {
            self.dirty = dirty;
        }
        fn get_start_pos(&self) -> [f32; 3] {
            [1.0, 2.0, 3.0]
        }
        fn get_end_pos(&self) -> [f32; 3] {
            [4.0, 5.0, 6.0]
        }
        fn get_width_scale(&self) -> f32 {
            0.5
        }
        fn init_laser(
            &mut self,
            _parent_id: Option<ObjectID>,
            _target_id: Option<ObjectID>,
            _start_pos: Option<[f32; 3]>,
            _end_pos: Option<[f32; 3]>,
            _parent_bone_name: String,
            _size_delta_frames: i32,
        ) {
        }
        fn set_decay_frames(&mut self, _decay_frames: u32) {}
    }

    #[test]
    fn laser_draw_input_consumption_preserves_cpp_dirty_ordinal_semantics() {
        let mut clean = LaserProbe { dirty: false };
        assert!(consume_laser_update_draw_input(&mut clean, false).is_none());
        assert!(!clean.dirty);

        let mut dirty = LaserProbe { dirty: true };
        assert_eq!(
            consume_laser_update_draw_input(&mut dirty, false),
            Some(([1.0, 2.0, 3.0], [4.0, 5.0, 6.0], 0.5))
        );
        assert!(!dirty.dirty);

        let mut self_dirty = LaserProbe { dirty: false };
        assert_eq!(
            consume_laser_update_draw_input(&mut self_dirty, true),
            Some(([1.0, 2.0, 3.0], [4.0, 5.0, 6.0], 0.5))
        );
        assert!(!self_dirty.dirty);
    }

    #[derive(Default)]
    struct DefaultAnyModule;

    impl Snapshotable for DefaultAnyModule {
        fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
            let mut version: u8 = 0;
            xfer.xfer_version(&mut version, 1)
                .map_err(|e| e.to_string())?;
            Ok(())
        }

        fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
            let mut version: u8 = 0;
            xfer.xfer_version(&mut version, 1)
                .map_err(|e| e.to_string())?;
            Ok(())
        }

        fn load_post_process(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    impl Module for DefaultAnyModule {}

    #[test]
    fn module_default_as_any_supports_downcast_without_override() {
        let mut module = DefaultAnyModule;

        assert!(module.as_any().downcast_ref::<DefaultAnyModule>().is_some());
        assert!(
            module
                .as_any_mut()
                .downcast_mut::<DefaultAnyModule>()
                .is_some()
        );
    }

    #[test]
    fn session_fork_and_transaction_remap_preserve_aliases_and_isolation() {
        let data = ModuleDataHandle::new(BaseModuleData::new());
        data.write().set_module_tag_name_key(9);
        let alias = data.clone();
        let allocation = std::ptr::from_ref(&*data.read());
        let mut session = ModuleDataRemap::default();
        let session_data = session.remap(&data);
        assert!(ModuleDataHandle::ptr_eq(
            &session_data,
            &session.remap(&alias)
        ));
        assert!(!ModuleDataHandle::ptr_eq(&data, &session_data));
        session_data.write().set_module_tag_name_key(21);
        assert_eq!(data.read().get_module_tag_name_key(), 9);

        let mut rejected = ModuleDataRemap::transaction_fork();
        rejected.remap(&data).write().set_module_tag_name_key(37);
        drop(rejected);
        assert_eq!(alias.read().get_module_tag_name_key(), 9);
        assert!(std::ptr::eq(allocation, &*data.read()));

        let untouched = ModuleDataHandle::new(BaseModuleData::new());
        untouched.write().set_module_tag_name_key(5);
        let mut accepted = ModuleDataRemap::transaction_fork();
        let staged = accepted.remap(&data);
        let staged_untouched = accepted.remap(&untouched);
        staged.write().set_module_tag_name_key(44);
        // An untouched definition must not be overwritten at commit.
        untouched.write().set_module_tag_name_key(6);
        assert!(ModuleDataHandle::ptr_eq(&accepted.restore(&staged), &alias));
        assert!(ModuleDataHandle::ptr_eq(
            &accepted.restore(&staged_untouched),
            &untouched
        ));
        accepted.commit();
        assert_eq!(alias.read().get_module_tag_name_key(), 44);
        assert!(std::ptr::eq(allocation, &*data.read()));
        assert_eq!(untouched.read().get_module_tag_name_key(), 6);
        assert_eq!(session_data.read().get_module_tag_name_key(), 21);
    }

    #[test]
    fn base_object_module_xfer_writes_object_and_module_versions() {
        let module_data = ModuleDataHandle::new(BaseModuleData::new());
        let mut module = BaseObjectModule::new(module_data, 0, None);

        assert_eq!(xfer_bytes(&mut module), vec![1, 1]);
    }

    #[test]
    fn base_drawable_module_xfer_writes_drawable_and_module_versions() {
        let module_data = ModuleDataHandle::new(BaseModuleData::new());
        let mut module = BaseDrawableModule::new(module_data, 0, None);

        assert_eq!(xfer_bytes(&mut module), vec![1, 1]);
    }

    #[test]
    fn upgrade_mux_data_resolves_and_caches_activation_masks() {
        initialize_upgrade_center();

        let activation_name = AsciiString::from("UpgradeMuxDataActivationTest");
        let conflicting_name = AsciiString::from("UpgradeMuxDataConflictTest");
        let (activation_mask, conflicting_mask) = {
            let center = get_upgrade_center();
            let mut center = center.write().expect("UpgradeCenter poisoned");
            let activation_mask = center
                .new_upgrade(activation_name.clone())
                .get_mask()
                .bits();
            let conflicting_mask = center
                .new_upgrade(conflicting_name.clone())
                .get_mask()
                .bits();
            (activation_mask, conflicting_mask)
        };

        let mut mux_data = UpgradeMuxData::new();
        mux_data
            .activation_upgrade_names
            .push(activation_name.clone());
        mux_data
            .activation_upgrade_names
            .push(AsciiString::from("None"));
        mux_data.conflicting_upgrade_names.push(conflicting_name);

        assert_eq!(
            mux_data.get_upgrade_activation_masks(),
            (activation_mask, conflicting_mask)
        );
        assert_eq!(
            mux_data.trigger_upgrade_names(),
            &[activation_name, AsciiString::from("None")]
        );
        assert!(mux_data.activation_upgrade_names().is_empty());
        assert!(mux_data.conflicting_upgrade_names().is_empty());

        assert_eq!(
            mux_data.get_upgrade_activation_masks(),
            (activation_mask, conflicting_mask)
        );
    }

    #[test]
    #[should_panic(expected = "UpgradeMuxDataMissingTest")]
    fn upgrade_mux_data_rejects_unknown_activation_upgrade() {
        initialize_upgrade_center();

        let mut mux_data = UpgradeMuxData::new();
        mux_data
            .activation_upgrade_names
            .push(AsciiString::from("UpgradeMuxDataMissingTest"));

        let _ = mux_data.get_upgrade_activation_masks();
    }
}
