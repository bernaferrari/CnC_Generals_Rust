//! Per-frame update-module support types and interface.
//!
//! These live in `Common` (not GameLogic) so `Module::get_update_module_interface()`
//! can name the interface it returns. Common cannot reference GameLogic types, and
//! the module objects are type-erased to `Box<dyn Module>` at the `ModuleFactory`
//! boundary, so interface dispatch must be a vtable accessor on `Module` itself.
//!
//! Rust counterpart of the C++ multiple-inheritance interface casts:
//! `UpdateModule *m = static_cast<UpdateModule *>(module->DynamicInterfaceCast(
//!     ModuleInterfaceType::UPDATE));` becomes
//! `module.get_update_module_interface()` — same "ask the object for the
//! interface pointer" shape, no runtime type test at the call site.

use bitflags::bitflags;
use std::sync::{Arc, RwLock};

/// Existing shared update interface at the module-container boundary.
/// Mutable module ownership is migrated separately from scheduling.
pub type UpdateModulePtr = Arc<RwLock<dyn UpdateModuleInterface>>;

/// Synchronous access to the driving match's update schedule only.
/// This borrow cannot escape an update or discover another active world.
/// Copied inputs for the selected object-upgrade production route.
#[derive(Debug, Clone, Copy)]
pub struct UpgradeProductionObservation {
    pub owner_sold: bool,
    pub handicap_time_multiplier: f32,
    pub energy_supply_ratio: f32,
}

/// Failure reported by match-owned minefield services.
/// Mirrors the outcomes GenerateMinefieldBehavior.cpp distinguishes:
/// skipped placements (no space / bad terrain) versus hard failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MinefieldServiceError {
    ObjectNotFound(u32),
    NoSpaceAvailable,
    InvalidPosition,
    Unavailable(String),
}

/// Owner footprint and mine radius resolved before placement
/// (GenerateMinefieldBehavior.cpp:376-392 geometry + mine bounding circle).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinefieldFootprint {
    pub center: [f32; 3],
    pub major_radius: f32,
    pub minor_radius: f32,
    pub rotation: f32,
    pub is_circular: bool,
    pub mine_radius: f32,
}

/// Match-owned object create/destroy, terrain/partition validation and
/// GameLogic random that GenerateMinefieldBehavior::update/placeMines use
/// (C++ `TheThingFactory->newObject`, `TheGameLogic->destroyObject`,
/// `TheTerrainLogic`, `ThePartitionManager`, `GameLogicRandomValueReal`).
/// Common-typed so the update schedule can supply it without naming GameLogic.
pub trait OwnedMinefieldServices {
    fn preflight(&self, owner: u32, template: &str)
    -> Result<MinefieldFootprint, MinefieldServiceError>;
    fn random_real(&mut self, low: f32, high: f32) -> f32;
    fn place(
        &mut self,
        owner: u32,
        template: &str,
        position: [f32; 3],
        skip: f32,
    ) -> Result<u32, MinefieldServiceError>;
    fn remove(&mut self, owner: u32, mine: u32) -> Result<(), MinefieldServiceError>;
    /// Owner's completed object-upgrade bits (C++ GenerateMinefieldBehavior.cpp:441
    /// `getObject()->hasUpgrade`). None when the owner is not visible to the match.
    fn owner_completed_upgrades(&self, _owner: u32) -> Option<u128> {
        None
    }
    /// C++ `TheTerrainLogic->getGroundHeight(x, y)` for ring/line mine points
    /// (`GenerateMinefieldBehavior.cpp:246, 307`). Returns `None` when the
    /// service carries no terrain (e.g. unit stub), keeping the caller's Z.
    fn ground_height(&self, _x: f32, _y: f32) -> Option<f32> {
        None
    }
}

pub trait UpdateScheduleContext {
    fn frame(&self) -> u32;
    /// The driving game's load state for synchronous presentation callbacks.
    fn loading_map(&self) -> Option<bool> {
        None
    }
    /// Finish the mounted mine's drain after its current module loan ends.
    fn stage_minefield_drain(&mut self, _amount: f32) -> bool {
        false
    }
    /// Destroy the registered owner after releasing the current update loan.
    fn stage_owner_destruction(&mut self) {}
    /// Owned minefield services for the driving match.
    /// Scheduling-only contexts own no world and return None.
    fn owned_minefield_services(&mut self) -> Option<&mut dyn OwnedMinefieldServices> {
        None
    }
    fn upgrade_production_observation(&self) -> Option<UpgradeProductionObservation> {
        None
    }
    fn change_owner_model_conditions(&mut self, _clear: u128, _set: u128) -> bool {
        false
    }

    /// Apply RadarUpdate's completed model transition to this registration's
    /// exact owner after releasing its installed module borrow.
    /// Scheduling-only contexts have no presentation owner.
    fn complete_radar_extension(&mut self) -> bool {
        false
    }

    /// Ignite a fire-spread target through the driving world's own scheduler
    /// and object table. Scheduling-only contexts own no ignition.
    fn ignite_fire_spread_target(&mut self, _object_id: u32) {}

    /// C++ reads the source's AFLAME bit directly; owned contexts resolve the
    /// exact owner in their own object table.
    fn fire_spread_source_is_aflame(&self, _owner_id: u32) -> bool {
        false
    }

    /// C++ `getClosestObject` with `FROM_CENTER_3D` and the flammable filter:
    /// the owned context answers from its own partition and object table.
    fn closest_fire_spread_target(&self, _owner_id: u32, _range: f32) -> Option<u32> {
        None
    }

    /// Execute the authored ember OCL for the source when this context owns a
    /// live creation factory; scheduling-only contexts do nothing.
    fn create_fire_spread_embers(&mut self, _owner_id: u32, _ocl: &str) {}

    /// Draw the next spread delay from the owning world's logic stream.
    /// Scheduling-only contexts keep the deterministic upper bound.
    fn fire_spread_random_int(&mut self, _lo: i32, hi: i32) -> i32 {
        hi
    }

    fn awaken(&mut self, module: &UpdateModulePtr, wake_frame: u32);
    fn unregister(&mut self, module: &UpdateModulePtr);
}

/// Update sleep time returned by helper modules
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum UpdateSleepTime {
    /// Update every frame
    None,
    /// Update after N frames
    Frames(u32),
    /// Never update again
    Forever,
}

impl UpdateSleepTime {
    pub const FOREVER: UpdateSleepTime = UpdateSleepTime::Forever;
    pub const NONE: UpdateSleepTime = UpdateSleepTime::None;

    pub fn frames(n: u32) -> Self {
        UpdateSleepTime::Frames(n)
    }

    /// Convert from u32 representation (for compatibility)
    /// 0 = None, u32::MAX = Forever, other = Frames(n)
    pub fn from_u32(value: u32) -> Self {
        match value {
            0 => UpdateSleepTime::None,
            u32::MAX => UpdateSleepTime::Forever,
            n => UpdateSleepTime::Frames(n),
        }
    }

    /// Convert to u32 representation (for compatibility)
    /// None = 0, Forever = u32::MAX, Frames(n) = n
    pub fn to_u32(self) -> u32 {
        match self {
            UpdateSleepTime::None => 0,
            UpdateSleepTime::Forever => u32::MAX,
            UpdateSleepTime::Frames(n) => n,
        }
    }

    /// Get the maximum of two sleep times
    pub fn max(self, other: Self) -> Self {
        if self > other { self } else { other }
    }
}

/// Phase ordering for sleepy updates (mirrors C++ SleepyUpdatePhase).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum SleepyUpdatePhase {
    Initial = 0,
    Physics = 1,
    Normal = 2,
    Final = 3,
}

impl Default for SleepyUpdatePhase {
    fn default() -> Self {
        SleepyUpdatePhase::Normal
    }
}

/// Disabled types (matching C++ DisabledType order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisabledType {
    DisabledDefault,
    DisabledHacked,
    DisabledEmp,
    Held,
    Paralyzed,
    DisabledUnmanned,
    DisabledUnderpowered,
    DisabledFreefall,
    DisabledAwestruck,
    DisabledBrainwashed,
    DisabledSubdued,
    DisabledScriptDisabled,
    DisabledScriptUnderpowered,
    DisabledAny,
    Unmanned, // Alias for DisabledUnmanned
}

bitflags! {
    /// Disabled mask (matching C++ DisabledMaskType)
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct DisabledMaskType: u32 {
        const DISABLED_DEFAULT = 1 << 0;
        const DISABLED_HACKED = 1 << 1;
        const DISABLED_EMP = 1 << 2;
        const HELD = 1 << 3;
        const PARALYZED = 1 << 4;
        const DISABLED_UNMANNED = 1 << 5;
        const DISABLED_UNDERPOWERED = 1 << 6;
        const DISABLED_FREEFALL = 1 << 7;
        const DISABLED_AWESTRUCK = 1 << 8;
        const DISABLED_BRAINWASHED = 1 << 9;
        const DISABLED_SUBDUED = 1 << 10;
        const DISABLED_SCRIPT_DISABLED = 1 << 11;
        const DISABLED_SCRIPT_UNDERPOWERED = 1 << 12;
    }
}

impl DisabledMaskType {
    pub fn none() -> Self {
        Self::empty()
    }

    pub fn any(&self) -> bool {
        !self.is_empty()
    }

    pub fn test(&self, disabled_type: DisabledType) -> bool {
        match disabled_type {
            DisabledType::DisabledDefault => self.contains(Self::DISABLED_DEFAULT),
            DisabledType::DisabledHacked => self.contains(Self::DISABLED_HACKED),
            DisabledType::DisabledEmp => self.contains(Self::DISABLED_EMP),
            DisabledType::Held => self.contains(Self::HELD),
            DisabledType::Paralyzed => self.contains(Self::PARALYZED),
            DisabledType::DisabledSubdued => self.contains(Self::DISABLED_SUBDUED),
            DisabledType::DisabledUnmanned | DisabledType::Unmanned => {
                self.contains(Self::DISABLED_UNMANNED)
            }
            DisabledType::DisabledUnderpowered => self.contains(Self::DISABLED_UNDERPOWERED),
            DisabledType::DisabledFreefall => self.contains(Self::DISABLED_FREEFALL),
            DisabledType::DisabledAwestruck => self.contains(Self::DISABLED_AWESTRUCK),
            DisabledType::DisabledBrainwashed => self.contains(Self::DISABLED_BRAINWASHED),
            DisabledType::DisabledScriptDisabled => self.contains(Self::DISABLED_SCRIPT_DISABLED),
            DisabledType::DisabledScriptUnderpowered => {
                self.contains(Self::DISABLED_SCRIPT_UNDERPOWERED)
            }
            DisabledType::DisabledAny => self.any(),
        }
    }

    pub fn set_disabled(&mut self, disabled_type: DisabledType) {
        match disabled_type {
            DisabledType::DisabledDefault => *self |= Self::DISABLED_DEFAULT,
            DisabledType::DisabledHacked => *self |= Self::DISABLED_HACKED,
            DisabledType::DisabledEmp => *self |= Self::DISABLED_EMP,
            DisabledType::Held => *self |= Self::HELD,
            DisabledType::Paralyzed => *self |= Self::PARALYZED,
            DisabledType::DisabledSubdued => *self |= Self::DISABLED_SUBDUED,
            DisabledType::DisabledUnmanned | DisabledType::Unmanned => {
                *self |= Self::DISABLED_UNMANNED
            }
            DisabledType::DisabledUnderpowered => *self |= Self::DISABLED_UNDERPOWERED,
            DisabledType::DisabledFreefall => *self |= Self::DISABLED_FREEFALL,
            DisabledType::DisabledAwestruck => *self |= Self::DISABLED_AWESTRUCK,
            DisabledType::DisabledBrainwashed => *self |= Self::DISABLED_BRAINWASHED,
            DisabledType::DisabledScriptDisabled => *self |= Self::DISABLED_SCRIPT_DISABLED,
            DisabledType::DisabledScriptUnderpowered => *self |= Self::DISABLED_SCRIPT_UNDERPOWERED,
            DisabledType::DisabledAny => {} // No-op for aggregated state
        }
    }

    pub fn clear(&mut self, disabled_type: DisabledType) {
        match disabled_type {
            DisabledType::DisabledDefault => *self &= !Self::DISABLED_DEFAULT,
            DisabledType::DisabledHacked => *self &= !Self::DISABLED_HACKED,
            DisabledType::DisabledEmp => *self &= !Self::DISABLED_EMP,
            DisabledType::Held => *self &= !Self::HELD,
            DisabledType::Paralyzed => *self &= !Self::PARALYZED,
            DisabledType::DisabledSubdued => *self &= !Self::DISABLED_SUBDUED,
            DisabledType::DisabledUnmanned | DisabledType::Unmanned => {
                *self &= !Self::DISABLED_UNMANNED
            }
            DisabledType::DisabledUnderpowered => *self &= !Self::DISABLED_UNDERPOWERED,
            DisabledType::DisabledFreefall => *self &= !Self::DISABLED_FREEFALL,
            DisabledType::DisabledAwestruck => *self &= !Self::DISABLED_AWESTRUCK,
            DisabledType::DisabledBrainwashed => *self &= !Self::DISABLED_BRAINWASHED,
            DisabledType::DisabledScriptDisabled => *self &= !Self::DISABLED_SCRIPT_DISABLED,
            DisabledType::DisabledScriptUnderpowered => {
                *self &= !Self::DISABLED_SCRIPT_UNDERPOWERED
            }
            // C++ Object.cpp:2217-2221: DISABLED_ANY is a query wildcard, not a clearable bit.
            DisabledType::DisabledAny => {}
        }
    }
}

/// Type alias for backward compatibility with C++ naming
pub type DisabledMask = DisabledMaskType;

/// Update module interface for general updates (matching C++ UpdateModuleInterface)
pub trait UpdateModuleInterface: Send + Sync {
    /// Synchronize a module's saved clock after the scheduler changes its deadline.
    fn record_scheduled_wake(&mut self, _frame: u32, _phase: SleepyUpdatePhase) {}

    /// Update the module
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(UpdateSleepTime::None)
    }
    /// Execute with explicit access to this match's schedule.
    /// Legacy behaviors may implement only update_simple, so preserve that hook.
    /// Context-aware behaviors override this method directly.
    fn update_scheduled(
        &mut self,
        _context: &mut dyn UpdateScheduleContext,
    ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.update_simple())
    }

    /// A bounded production continuation taken after the installed entry borrow.
    /// The scheduler releases this interface borrow before running effects.
    fn take_completed_upgrade(&mut self) -> Option<String> {
        None
    }
    fn resume_completed_upgrade(&mut self, _context: &mut dyn UpdateScheduleContext) {}

    /// Simplified update hook most modules implement
    fn update_simple(&mut self) -> UpdateSleepTime {
        match self.update() {
            Ok(sleep) => sleep,
            Err(_) => UpdateSleepTime::None,
        }
    }
    /// Get disabled types to process
    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        DisabledMaskType::empty() // Default: process no disabled types
    }
    /// Phase hint executed after this module wakes.
    fn get_update_phase(&self) -> SleepyUpdatePhase {
        SleepyUpdatePhase::Normal
    }

    /// Lifecycle hook when object is created (matches C++ Module::OnObjectCreated).
    fn on_object_created(&mut self) {
        let _ = self;
    }

    /// INI module name. Default empty so unnamed updates do not match a reschedule.
    fn module_name(&self) -> &str {
        ""
    }
}
