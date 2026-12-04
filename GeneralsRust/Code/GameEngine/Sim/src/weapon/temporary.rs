//! Retained weapon state and source roles for the damaged and dead behavior modules.

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};

mod firing;
pub use firing::{
    TemporaryWeaponStoreFields, apply_private_fire_mutation, load_ammo_now,
    promote_temporary_weapon_status,
};

const DAMAGE_NUM_TYPES: u32 = crate::damage::DAMAGE_TYPE_COUNT as u32;
const DEATH_NUM_TYPES: u32 = crate::damage::DEATH_TYPE_COUNT as u32;
const OBJECT_STATUS_COUNT: u32 =
    generals_game_domain::object_status::OBJECT_STATUS_BIT_NAME_LIST.len() as u32;
const VETERANCY_LEVEL_COUNT: u32 = crate::object::veterancy::VETERANCY_LEVEL_COUNT as u32;

/// C++ `NO_MAX_SHOTS_LIMIT` (`Weapon.h`).
pub const TEMPORARY_WEAPON_NO_MAX_SHOTS_LIMIT: i32 = i32::MAX;

const fn low_mask_u64(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

const fn low_mask_u32(bits: u32) -> u32 {
    if bits >= 32 {
        u32::MAX
    } else {
        (1u32 << bits) - 1
    }
}

const fn low_mask_u8(bits: u32) -> u8 {
    if bits >= 8 {
        u8::MAX
    } else {
        ((1u16 << bits) - 1) as u8
    }
}

/// C++ `DamageTypeFlags` as used only by this module data.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWeaponDamageTypeMask(pub u64);

impl FireWeaponDamageTypeMask {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(low_mask_u64(DAMAGE_NUM_TYPES));

    #[inline]
    pub const fn contains_ordinal(self, ordinal: u32) -> bool {
        ordinal < DAMAGE_NUM_TYPES && (self.0 & (1u64 << ordinal)) != 0
    }
}

impl Default for FireWeaponDamageTypeMask {
    fn default() -> Self {
        Self::ALL
    }
}

/// C++ `DeathTypeFlags` as used by `DieMuxData`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWeaponDeathTypeMask(pub u32);

impl FireWeaponDeathTypeMask {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(low_mask_u32(DEATH_NUM_TYPES));

    #[inline]
    pub const fn contains_ordinal(self, ordinal: u32) -> bool {
        ordinal < DEATH_NUM_TYPES && (self.0 & (1u32 << ordinal)) != 0
    }
}

impl Default for FireWeaponDeathTypeMask {
    fn default() -> Self {
        Self::ALL
    }
}

/// C++ `VeterancyLevelFlags` as used by `DieMuxData`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWeaponVeterancyLevelMask(pub u8);

impl FireWeaponVeterancyLevelMask {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(low_mask_u8(VETERANCY_LEVEL_COUNT));

    #[inline]
    pub const fn contains_ordinal(self, ordinal: u32) -> bool {
        ordinal < VETERANCY_LEVEL_COUNT && (self.0 & (1u8 << ordinal)) != 0
    }
}

impl Default for FireWeaponVeterancyLevelMask {
    fn default() -> Self {
        Self::ALL
    }
}

/// C++ `ObjectStatusMaskType` as used by `DieMuxData`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FireWeaponObjectStatusMask(pub u64);

impl FireWeaponObjectStatusMask {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(low_mask_u64(OBJECT_STATUS_COUNT));

    #[inline]
    pub const fn contains_ordinal(self, ordinal: u32) -> bool {
        ordinal < OBJECT_STATUS_COUNT && (self.0 & (1u64 << ordinal)) != 0
    }

    #[inline]
    pub const fn intersects(self, object_statuses: u64) -> bool {
        (self.0 & object_statuses) != 0
    }

    #[inline]
    pub const fn is_subset_of(self, object_statuses: u64) -> bool {
        self.0 == 0 || (self.0 & object_statuses) == self.0
    }
}

/// One source-authored `UpgradeMuxData` payload.  Upgrade names intentionally
/// remain names here: Main has no global UpgradeStore mask allocation at the
/// template parser boundary, and resolving them earlier would make inherited
/// Object INI data depend on load order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWeaponUpgradeMuxMetadata {
    /// C++ `TriggeredBy` / `m_activationUpgradeNames`, in source token order.
    pub triggered_by: Vec<String>,
    /// C++ `ConflictsWith` / `m_conflictingUpgradeNames`.
    pub conflicts_with: Vec<String>,
    /// C++ `RemovesUpgrades` / `m_removalUpgradeNames`.
    pub removes_upgrades: Vec<String>,
    /// C++ `FXListUpgrade`, retained as a source reference.  `None` covers
    /// both an omitted field and C++ `FXListUpgrade = None`.
    pub fx_list_upgrade: Option<String>,
    /// C++ `RequiresAllTriggers`, whose constructor default is false.
    pub requires_all_triggers: bool,
}

impl FireWeaponUpgradeMuxMetadata {
    fn owns_named_upgrade(owned: &[&str], name: &str) -> bool {
        owned.iter().any(|tag| tag.eq_ignore_ascii_case(name))
    }

    /// C++ `UpgradeMux::attemptUpgrade` / `wouldUpgrade` TriggeredBy check.
    /// `StartsActive` is handled by the caller via `upgrade_executed`.
    pub fn triggered_by_owned(&self, owned: &[&str]) -> bool {
        if self.triggered_by.is_empty() {
            return false;
        }
        if self.requires_all_triggers {
            self.triggered_by
                .iter()
                .all(|need| Self::owns_named_upgrade(owned, need))
        } else {
            self.triggered_by
                .iter()
                .any(|need| Self::owns_named_upgrade(owned, need))
        }
    }

    /// C++ `FireWeaponWhenDeadBehavior::onDie` lines 81-88:
    /// ConflictsWith skips only when the object or player *owns* a conflicting upgrade.
    pub fn conflicts_with_owned(&self, owned: &[&str]) -> bool {
        !self.conflicts_with.is_empty()
            && self
                .conflicts_with
                .iter()
                .any(|need| Self::owns_named_upgrade(owned, need))
    }
}

/// The four C++ `BodyDamageType` choices used by this behavior.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FireWeaponBodyDamageState {
    Pristine = 0,
    Damaged = 1,
    ReallyDamaged = 2,
    Rubble = 3,
}

impl FireWeaponBodyDamageState {
    pub const ALL: [Self; 4] = [
        Self::Pristine,
        Self::Damaged,
        Self::ReallyDamaged,
        Self::Rubble,
    ];
}

/// The exact C++ field and Xfer ordering of a damaged-behavior's eight owned
/// `Weapon*` values.  Do not collapse these into an ordinary PRIMARY slot:
/// two source fields naming the same WeaponTemplate still own separate clip,
/// reload, barrel, and projectile-stream state.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FireWeaponWhenDamagedWeaponRole {
    ReactionPristine = 0,
    ReactionDamaged = 1,
    ReactionReallyDamaged = 2,
    ReactionRubble = 3,
    ContinuousPristine = 4,
    ContinuousDamaged = 5,
    ContinuousReallyDamaged = 6,
    ContinuousRubble = 7,
}

impl FireWeaponWhenDamagedWeaponRole {
    /// C++ `FireWeaponWhenDamagedBehavior::xfer` order.
    pub const XFER_ORDER: [Self; 8] = [
        Self::ReactionPristine,
        Self::ReactionDamaged,
        Self::ReactionReallyDamaged,
        Self::ReactionRubble,
        Self::ContinuousPristine,
        Self::ContinuousDamaged,
        Self::ContinuousReallyDamaged,
        Self::ContinuousRubble,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn body_damage_state(self) -> FireWeaponBodyDamageState {
        match self {
            Self::ReactionPristine | Self::ContinuousPristine => {
                FireWeaponBodyDamageState::Pristine
            }
            Self::ReactionDamaged | Self::ContinuousDamaged => FireWeaponBodyDamageState::Damaged,
            Self::ReactionReallyDamaged | Self::ContinuousReallyDamaged => {
                FireWeaponBodyDamageState::ReallyDamaged
            }
            Self::ReactionRubble | Self::ContinuousRubble => FireWeaponBodyDamageState::Rubble,
        }
    }

    #[inline]
    pub const fn is_continuous(self) -> bool {
        matches!(
            self,
            Self::ContinuousPristine
                | Self::ContinuousDamaged
                | Self::ContinuousReallyDamaged
                | Self::ContinuousRubble
        )
    }
}

/// Stable identity of one C++ `FireWeaponWhenDamagedBehavior` owned Weapon.
/// `module_source_index` is the declaration index in the fully inherited
/// `ObjectDefinition::behavior_modules` vector, not a template-name-derived
/// key.  That makes two same-template modules independently addressable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TemporaryWeaponRuntimeKey {
    pub module_source_index: u32,
    pub role: FireWeaponWhenDamagedWeaponRole,
}

/// C++ allocates all damaged-behavior weapons with `PRIMARY_WEAPON`, even
/// when their owner object's normal weapon set has other slots.
///
/// `Weapon::xfer` uses `xferUser(sizeof(WeaponSlotType))`; the original
/// unscoped C++ enum is a 32-bit signed value, not a compact byte.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemporaryWeaponSlot {
    Primary = 0,
    Secondary = 1,
    Tertiary = 2,
    /// C++ `WEAPONSLOT_COUNT`; never selected for these temporary weapons,
    /// but retained so the raw Xfer enum domain is not narrowed.
    Count = 3,
}

impl Default for TemporaryWeaponSlot {
    fn default() -> Self {
        Self::Primary
    }
}

/// C++ `WeaponStatus` wire ordinals (`WeaponStatus.h`). `Weapon::xfer` writes
/// `sizeof(WeaponStatus)`, so retain the original 32-bit enum width even
/// though this source foundation only uses the five named values.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemporaryWeaponStatus {
    ReadyToFire = 0,
    OutOfAmmo = 1,
    BetweenFiringShots = 2,
    ReloadingClip = 3,
    PreAttack = 4,
    /// C++ `WEAPON_STATUS_COUNT`; a sentinel rather than a fireable state.
    Count = 5,
}

impl Default for TemporaryWeaponStatus {
    fn default() -> Self {
        // `Weapon::Weapon` starts empty; `FireWeaponWhenDamagedBehavior`
        // subsequently calls `reloadAmmo`, not `loadAmmoNow`.
        Self::OutOfAmmo
    }
}

/// One persistent C++ damaged-behavior `Weapon` allocation before its mutable
/// state is constructed.  The source template name is retained separately
/// from the object's normal primary/secondary/tertiary weapon references.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporaryWeaponRuntimeSpec {
    pub key: TemporaryWeaponRuntimeKey,
    pub weapon_template_name: String,
    pub weapon_slot: TemporaryWeaponSlot,
}

/// Authored template values consumed by the C++ `Weapon` constructor and
/// copy/assignment operators. This is deliberately an explicit value object
/// rather than a lookup by template name: temporary behavior state must never
/// guess these fields from an object or weapon basename.
///
/// The live Main factory and restore paths obtain these immutable values from
/// their receiving catalog before constructing retained temporary Weapons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporaryWeaponConstructionDefaults {
    pub min_target_pitch: f32,
    pub max_target_pitch: f32,
    pub shots_per_barrel: i32,
    pub suspend_fx_delay: u32,
    /// C++ template property consulted when firing; construction itself
    /// still initializes `m_leechWeaponRangeActive` to false.
    pub leech_range_weapon: bool,
    /// C++ `WeaponTemplate::m_clipSize`, retained for the initial
    /// `FireWeaponWhenDamagedBehavior` `reloadAmmo` call.
    pub clip_size: u32,
    /// C++ `WeaponTemplate::getClipReloadTime` in logic frames.  The host
    /// temporary bridge has no active upgrade-bonus authority yet, so this
    /// is the authored store value, not a template-name approximation.
    pub clip_reload_frames: u32,
    /// Number of authored scatter target entries used to rebuild the C++
    /// `m_scatterTargetsUnused` index list on reload.
    pub scatter_target_count: u32,
}

impl TemporaryWeaponConstructionDefaults {
    /// Identical value extraction for owned and compatibility template lookup.
    pub fn from_weapon_template(template: &super::WeaponDefinition) -> Self {
        Self {
            min_target_pitch: template.min_target_pitch,
            max_target_pitch: template.max_target_pitch,
            shots_per_barrel: template.shots_per_barrel,
            suspend_fx_delay: template.suspend_fx_delay,
            leech_range_weapon: template.leech_range_weapon,
            clip_size: template.clip_size.max(0) as u32,
            clip_reload_frames: template.clip_reload_time.max(0) as u32,
            scatter_target_count: template.scatter_targets.len() as u32,
        }
    }
}

impl Default for TemporaryWeaponConstructionDefaults {
    fn default() -> Self {
        Self {
            min_target_pitch: -std::f32::consts::PI,
            max_target_pitch: std::f32::consts::PI,
            shots_per_barrel: 1,
            suspend_fx_delay: 0,
            leech_range_weapon: false,
            clip_size: 0,
            clip_reload_frames: 0,
            scatter_target_count: 0,
        }
    }
}

/// Mutable C++ `Weapon::xfer` payload for one damaged-behavior allocation.
///
/// `key` is Rust-side ownership identity and is not an additional C++ wire
/// field.  When persistence is added, the containing behavior writes its
/// eight optional states in [`FireWeaponWhenDamagedWeaponRole::XFER_ORDER`]
/// after its `UpgradeMux` flag, matching the C++ boolean-plus-snapshot loop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporaryWeaponRuntimeState {
    pub key: TemporaryWeaponRuntimeKey,
    /// C++ Weapon Xfer v2+ serializes the template name before the slot.
    pub weapon_template_name: String,
    pub weapon_slot: TemporaryWeaponSlot,
    pub status: TemporaryWeaponStatus,
    pub ammo_in_clip: u32,
    pub when_we_can_fire_again: u32,
    pub when_pre_attack_finished: u32,
    pub when_last_reload_started: u32,
    pub last_fire_frame: u32,
    /// C++ Weapon Xfer v3+ field.  It is not a rendering-only shortcut: the
    /// firing weapon's SuspendFX behavior must survive a save/load boundary.
    pub suspend_fx_frame: u32,
    pub projectile_stream_id: ObjectId,
    /// Wire-only compatibility placeholder immediately following
    /// `projectile_stream_id` in C++ `Weapon::xfer`. C++ saves a local
    /// `laserIDUnused` initialized to `INVALID_ID` and discards it on load;
    /// it must never become live weapon ownership in Rust. A future encoder
    /// therefore writes `INVALID_OBJECT_ID` here, while a decoder consumes
    /// the archived value before continuing with `max_shot_count`.
    pub laser_object_id_unused: ObjectId,
    pub max_shot_count: i32,
    pub current_barrel: i32,
    pub num_shots_for_current_barrel: i32,
    pub scatter_targets_unused: Vec<i32>,
    pub pitch_limited: bool,
    pub leech_weapon_range_active: bool,
}

impl TemporaryWeaponRuntimeState {
    /// Construct the mutable state initialized by C++ `Weapon::Weapon`.
    ///
    /// This mirrors `Weapon.cpp:1724-1743`: a new Weapon starts empty, uses
    /// the supplied slot, derives pitch limitation from the authored pitch
    /// window, initializes barrel cadence from `ShotsPerBarrel`, and schedules
    /// SuspendFX from the current logic frame. No reload or fire side effect
    /// occurs here; those belong to the eventual live Object/WeaponStore
    /// bridge.
    pub fn from_cxx_constructor(
        spec: &TemporaryWeaponRuntimeSpec,
        defaults: TemporaryWeaponConstructionDefaults,
        logic_frame: u32,
    ) -> Self {
        Self {
            key: spec.key,
            weapon_template_name: spec.weapon_template_name.clone(),
            weapon_slot: spec.weapon_slot,
            status: TemporaryWeaponStatus::OutOfAmmo,
            ammo_in_clip: 0,
            when_we_can_fire_again: 0,
            when_pre_attack_finished: 0,
            when_last_reload_started: 0,
            last_fire_frame: 0,
            // C++ UnsignedInt addition wraps on overflow.
            suspend_fx_frame: logic_frame.wrapping_add(defaults.suspend_fx_delay),
            projectile_stream_id: ObjectId(generals_game_domain::primitives::INVALID_ID),
            // `Weapon::xfer` consumes this local placeholder but never stores
            // it as live state.
            laser_object_id_unused: ObjectId(generals_game_domain::primitives::INVALID_ID),
            max_shot_count: TEMPORARY_WEAPON_NO_MAX_SHOTS_LIMIT,
            current_barrel: 0,
            num_shots_for_current_barrel: defaults.shots_per_barrel,
            scatter_targets_unused: Vec::new(),
            pitch_limited: defaults.min_target_pitch > -std::f32::consts::PI
                || defaults.max_target_pitch < std::f32::consts::PI,
            leech_weapon_range_active: false,
        }
    }

    /// Mirror C++ `Weapon(const Weapon&)`.
    ///
    /// C++ copies the template/slot identity and the source's
    /// `m_suspendFXFrame`, but intentionally drops every other mutable value:
    /// copied Weapons lose ammo, cooldown, projectile ownership, barrel
    /// progress, scatter targets, and active leech state. The destination
    /// defaults are explicit so the copied template's authored fields remain
    /// available without a template-name lookup.
    pub fn from_cxx_copy(source: &Self, defaults: TemporaryWeaponConstructionDefaults) -> Self {
        // C++ copies m_template and m_wslot from `that`. The Rust ownership
        // key is likewise copied; assignment below deliberately preserves
        // the receiving owner's key because it is not a C++ wire field.
        let source_spec = TemporaryWeaponRuntimeSpec {
            key: source.key,
            weapon_template_name: source.weapon_template_name.clone(),
            weapon_slot: source.weapon_slot,
        };
        let mut copied = Self::from_cxx_constructor(&source_spec, defaults, 0);
        copied.suspend_fx_frame = source.suspend_fx_frame;
        copied
    }

    /// Mirror C++ `Weapon::operator=`.
    ///
    /// Assignment has the same reset semantics as copy construction and
    /// preserves only the source SuspendFX frame. The destination identity is
    /// supplied by its owner, never copied from another behavior role.
    pub fn assign_from_cxx(
        &mut self,
        source: &Self,
        defaults: TemporaryWeaponConstructionDefaults,
    ) {
        let destination_key = self.key;
        let mut assigned = Self::from_cxx_copy(source, defaults);
        assigned.key = destination_key;
        *self = assigned;
    }

    /// Mirror the initial `Weapon::reloadAmmo(source)` performed by
    /// `FireWeaponWhenDamagedBehavior` after construction.  This is kept
    /// separate from [`Self::from_cxx_constructor`] because the C++ copy and
    /// assignment operators deliberately do *not* reload their destination.
    pub fn reload_ammo_from_cxx(
        &mut self,
        defaults: TemporaryWeaponConstructionDefaults,
        logic_frame: u32,
    ) {
        self.ammo_in_clip = if defaults.clip_size == 0 {
            TEMPORARY_WEAPON_NO_MAX_SHOTS_LIMIT as u32
        } else {
            defaults.clip_size
        };
        self.status = TemporaryWeaponStatus::ReloadingClip;
        self.when_last_reload_started = logic_frame;
        self.when_we_can_fire_again = logic_frame.wrapping_add(defaults.clip_reload_frames);
        self.scatter_targets_unused = (0..defaults.scatter_target_count)
            .filter_map(|index| i32::try_from(index).ok())
            .collect();
    }

    /// A runtime state must stay paired to its exact allocation spec.  A
    /// loader uses this to reject mismatched template/role data rather
    /// than silently transferring a cooldown into another temporary weapon.
    #[inline]
    pub fn matches_spec(&self, spec: &TemporaryWeaponRuntimeSpec) -> bool {
        self.key == spec.key
            && self
                .weapon_template_name
                .eq_ignore_ascii_case(&spec.weapon_template_name)
            && self.weapon_slot == spec.weapon_slot
    }
}

/// Object-owned continuation of C++ `FireWeaponWhenDamagedBehavior`.
/// The typed object snapshot keeps each retained weapon with its source role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWeaponWhenDamagedRuntimeState {
    pub module_source_index: u32,
    /// C++ `UpdateModule::m_nextCallFrameAndPhase`, written by the base
    /// `UpdateModule::xfer` after its base-version chain and before the
    /// behavior's `UpgradeMux` state. The two low phase bits are deliberately
    /// retained verbatim; C++ repairs them to the module's update phase only
    /// while loading the concrete runtime module.
    pub next_call_frame_and_phase: u32,
    /// C++ `UpgradeMux::m_upgradeExecuted`, Xferred before all eight weapons.
    pub upgrade_executed: bool,
    /// Positional C++ Xfer slots in `FireWeaponWhenDamagedWeaponRole::XFER_ORDER`.
    pub weapons: [Option<TemporaryWeaponRuntimeState>; 8],
}

impl Default for FireWeaponWhenDamagedRuntimeState {
    fn default() -> Self {
        Self {
            module_source_index: 0,
            next_call_frame_and_phase: 0,
            upgrade_executed: false,
            weapons: std::array::from_fn(|_| None),
        }
    }
}

impl FireWeaponWhenDamagedRuntimeState {
    /// Ensure a future snapshot loader cannot attach a behavior state to a
    /// different inherited source module merely because both declarations
    /// happen to reference the same temporary weapon template.
    #[inline]
    pub fn belongs_to_metadata(&self, metadata: &FireWeaponWhenDamagedMetadata) -> bool {
        self.module_source_index == metadata.module_source_index
    }

    #[inline]
    pub fn weapon(&self, key: TemporaryWeaponRuntimeKey) -> Option<&TemporaryWeaponRuntimeState> {
        (key.module_source_index == self.module_source_index)
            .then(|| self.weapons[key.role.index()].as_ref())
            .flatten()
            .filter(|state| state.key == key)
    }

    #[inline]
    pub fn weapon_mut(
        &mut self,
        key: TemporaryWeaponRuntimeKey,
    ) -> Option<&mut TemporaryWeaponRuntimeState> {
        (key.module_source_index == self.module_source_index)
            .then(|| self.weapons[key.role.index()].as_mut())
            .flatten()
            .filter(|state| state.key == key)
    }

    /// Replace exactly one owned weapon state.  A key for another behavior is
    /// rejected instead of being redirected into this behavior's PRIMARY slot.
    pub fn replace_weapon_state(&mut self, state: TemporaryWeaponRuntimeState) -> bool {
        if state.key.module_source_index != self.module_source_index {
            return false;
        }
        let role_index = state.key.role.index();
        self.weapons[role_index] = Some(state);
        true
    }
}

/// Source metadata for one `FireWeaponWhenDamagedBehavior` declaration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FireWeaponWhenDamagedMetadata {
    pub module_source_index: u32,
    pub module_tag: Option<String>,
    pub starts_active: bool,
    pub damage_types: FireWeaponDamageTypeMask,
    pub damage_amount: f32,
    pub upgrade_mux: FireWeaponUpgradeMuxMetadata,
    /// Exact C++ field ordering, indexed by
    /// [`FireWeaponWhenDamagedWeaponRole::XFER_ORDER`].
    pub weapon_template_names: [Option<String>; 8],
}

impl FireWeaponWhenDamagedMetadata {
    #[inline]
    pub fn weapon_template_name(&self, role: FireWeaponWhenDamagedWeaponRole) -> Option<&str> {
        self.weapon_template_names[role.index()].as_deref()
    }

    /// Build one spec for every C++-allocated damaged-behavior Weapon.  A
    /// shared source WeaponTemplate still produces multiple distinct keys.
    pub fn runtime_specs(&self) -> Vec<TemporaryWeaponRuntimeSpec> {
        FireWeaponWhenDamagedWeaponRole::XFER_ORDER
            .into_iter()
            .filter_map(|role| {
                self.weapon_template_name(role).map(|weapon_template_name| {
                    TemporaryWeaponRuntimeSpec {
                        key: TemporaryWeaponRuntimeKey {
                            module_source_index: self.module_source_index,
                            role,
                        },
                        weapon_template_name: weapon_template_name.to_string(),
                        weapon_slot: TemporaryWeaponSlot::Primary,
                    }
                })
            })
            .collect()
    }
}

/// Source metadata for one `FireWeaponWhenDeadBehavior` declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWeaponWhenDeadMetadata {
    pub module_source_index: u32,
    pub module_tag: Option<String>,
    pub starts_active: bool,
    pub death_weapon: Option<String>,
    pub upgrade_mux: FireWeaponUpgradeMuxMetadata,
    pub death_types: FireWeaponDeathTypeMask,
    pub veterancy_levels: FireWeaponVeterancyLevelMask,
    pub exempt_status: FireWeaponObjectStatusMask,
    pub required_status: FireWeaponObjectStatusMask,
}

/// Mutable C++ `UpgradeMux` state for one `FireWeaponWhenDeadBehavior`.
/// There is deliberately no persistent Weapon payload alongside it:
/// `createAndFireTempWeapon` allocates, loads, fires, and deletes a fresh
/// PRIMARY Weapon in the same death callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FireWeaponWhenDeadRuntimeState {
    pub module_source_index: u32,
    /// C++ `UpgradeMux::m_upgradeExecuted`, the only behavior-owned mutable
    /// state written by `FireWeaponWhenDeadBehavior::xfer` after base data.
    pub upgrade_executed: bool,
}

impl FireWeaponWhenDeadRuntimeState {
    #[inline]
    pub fn belongs_to_metadata(&self, metadata: &FireWeaponWhenDeadMetadata) -> bool {
        self.module_source_index == metadata.module_source_index
    }
}

impl FireWeaponWhenDeadMetadata {
    /// Exact pure `DieMuxData::isDieApplicable` gate.  C++ also checks
    /// `UNDER_CONSTRUCTION` and conflicting completed upgrades in `onDie`;
    /// those object/player-dependent gates intentionally remain outside this
    /// source record until live behavior activation is snapshot-safe.
    #[inline]
    pub const fn die_mux_allows(
        &self,
        death_type_ordinal: u32,
        veterancy_level_ordinal: u32,
        object_statuses: u64,
    ) -> bool {
        self.death_types.contains_ordinal(death_type_ordinal)
            && self
                .veterancy_levels
                .contains_ordinal(veterancy_level_ordinal)
            && !self.exempt_status.intersects(object_statuses)
            && self.required_status.is_subset_of(object_statuses)
    }

    /// C++ `TheWeaponStore::createAndFireTempWeapon` creates a fresh PRIMARY
    /// Weapon for every qualifying death, calls `loadAmmoNow`, fires it, then
    /// deletes it.  It deliberately has no persistent runtime state/Xfer slot.
    pub fn ephemeral_weapon_spec(&self) -> Option<FireWeaponWhenDeadEphemeralWeaponSpec> {
        self.death_weapon.as_deref().map(|weapon_template_name| {
            FireWeaponWhenDeadEphemeralWeaponSpec {
                module_source_index: self.module_source_index,
                weapon_template_name: weapon_template_name.to_string(),
                weapon_slot: TemporaryWeaponSlot::Primary,
            }
        })
    }
}

/// One C++ `createAndFireTempWeapon` request.  Unlike
/// [`TemporaryWeaponRuntimeSpec`], this has no durable Weapon instance and
/// therefore must never be appended to a save snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWeaponWhenDeadEphemeralWeaponSpec {
    pub module_source_index: u32,
    pub weapon_template_name: String,
    pub weapon_slot: TemporaryWeaponSlot,
}

/// Object-owned temporary-behavior runtime.  The vectors are declaration
/// ordered, matching C++'s module ownership order; each damaged behavior
/// retains eight independent PRIMARY `Weapon` payloads and each dead behavior
/// retains only its `UpgradeMux` bit because its PRIMARY weapon is created,
/// fired, and deleted inside `onDie`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporaryWeaponRuntimeBundle {
    pub damaged: Vec<FireWeaponWhenDamagedRuntimeState>,
    pub dead: Vec<FireWeaponWhenDeadRuntimeState>,
}

impl TemporaryWeaponRuntimeBundle {
    #[inline]
    pub fn has_behavior_modules(&self) -> bool {
        !self.damaged.is_empty() || !self.dead.is_empty()
    }

    /// Construct the same private Weapon payloads with explicit immutable
    /// definition access. A receiving miss stays absent, without ambient lookup.
    pub fn from_metadata(
        damaged_metadata: &[FireWeaponWhenDamagedMetadata],
        dead_metadata: &[FireWeaponWhenDeadMetadata],
        logic_frame: u32,
        mut lookup: impl FnMut(&str) -> Option<TemporaryWeaponConstructionDefaults>,
    ) -> Self {
        let damaged = damaged_metadata
            .iter()
            .map(|metadata| {
                let mut runtime = FireWeaponWhenDamagedRuntimeState {
                    module_source_index: metadata.module_source_index,
                    upgrade_executed: metadata.starts_active,
                    ..Default::default()
                };
                for spec in metadata.runtime_specs() {
                    let Some(defaults) = lookup(&spec.weapon_template_name) else {
                        continue;
                    };
                    let mut state = TemporaryWeaponRuntimeState::from_cxx_constructor(
                        &spec,
                        defaults,
                        logic_frame,
                    );
                    state.reload_ammo_from_cxx(defaults, logic_frame);
                    let _ = runtime.replace_weapon_state(state);
                }
                runtime
            })
            .collect();

        let dead = dead_metadata
            .iter()
            .map(|metadata| FireWeaponWhenDeadRuntimeState {
                module_source_index: metadata.module_source_index,
                // C++ `StartsActive = Yes` executes the UpgradeMux on create.
                upgrade_executed: metadata.starts_active,
            })
            .collect();

        Self { damaged, dead }
    }

    /// Validate a loaded tail against the restored template's source-ordered
    /// behavior metadata.  This prevents a same-template temporary weapon or
    /// inherited module from receiving another module's cooldown/barrel state.
    pub fn matches_metadata(
        &self,
        damaged_metadata: &[FireWeaponWhenDamagedMetadata],
        dead_metadata: &[FireWeaponWhenDeadMetadata],
    ) -> bool {
        if self.damaged.len() != damaged_metadata.len() || self.dead.len() != dead_metadata.len() {
            return false;
        }

        self.damaged
            .iter()
            .zip(damaged_metadata)
            .all(|(runtime, metadata)| {
                runtime.belongs_to_metadata(metadata)
                    && FireWeaponWhenDamagedWeaponRole::XFER_ORDER
                        .into_iter()
                        .enumerate()
                        .all(|(index, role)| {
                            runtime.weapons[index].as_ref().is_none_or(|state| {
                                state.matches_spec(&TemporaryWeaponRuntimeSpec {
                                    key: TemporaryWeaponRuntimeKey {
                                        module_source_index: metadata.module_source_index,
                                        role,
                                    },
                                    weapon_template_name: metadata
                                        .weapon_template_name(role)
                                        .unwrap_or_default()
                                        .to_string(),
                                    weapon_slot: TemporaryWeaponSlot::Primary,
                                })
                            })
                        })
            })
            && self
                .dead
                .iter()
                .zip(dead_metadata)
                .all(|(runtime, metadata)| runtime.belongs_to_metadata(metadata))
    }
}
