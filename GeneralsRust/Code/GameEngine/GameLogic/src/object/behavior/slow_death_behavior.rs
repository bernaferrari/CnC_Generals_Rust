//! Port of `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Behavior/SlowDeathBehavior.cpp`.
//!
//! SlowDeathBehavior - Rust conversion of C++ SlowDeathBehavior
//!
//! Update that will count down a lifetime and destroy object when it reaches zero
//! Original Author: Colin Day, December 2001
//! Rust conversion: 2025

use crate::common::INVALID_ID;
use crate::common::{
    Bool, Byte, Coord3D, DisabledMaskType, DisabledType, ICoord3D, Int, KindOf,
    LOGICFRAMES_PER_SECOND, Matrix3D, ModuleData, ObjectID, PI, Real, SECONDS_PER_LOGICFRAME_REAL,
    UnsignedInt, Vector3,
};
use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

/// Wave 413: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

// Forward declarations - assume these exist
use crate::MAKE_MODELCONDITION_MASK;
use crate::common::{
    GameLogic, GameLogicRandomValue, GameLogicRandomValueReal, MODELCONDITION_EXPLODED_BOUNCING,
    MODELCONDITION_EXPLODED_FLAILING, MODELCONDITION_PARACHUTING, ModelConditionFlags,
    PartitionManager, TheFXListStore, TheGameLODManager, TheGameLogic, TheObjectCreationListStore,
};
use crate::damage::{DamageInfo, DamageType, DeathType};
use crate::drawable::Drawable;
use crate::effects::{FXList, ObjectCreationList};
use crate::modules::{
    AIUpdateInterface, AIUpdateInterfaceExt, BehaviorModule, BehaviorModuleInterface,
    BodyModuleInterface, DieModuleInterface, MODULEINTERFACE_DIE, MODULEINTERFACE_UPDATE,
    ModuleInterface, PhysicsBehavior, PhysicsBehaviorExt, SlavedUpdateInterface,
    SlowDeathBehaviorInterface as ModuleSlowDeathBehaviorInterface, UPDATE_SLEEP,
    UPDATE_SLEEP_FOREVER, UPDATE_SLEEP_NONE, UpdateModule, UpdateModuleInterface, UpdateModulePtr,
    UpdateSleepTime,
};
use crate::object::behavior::behavior_module::{BehaviorModuleData, xfer_update_module_base_state};
use crate::weapon::with_weapon_store;
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
pub type DieMuxData = crate::object::die::DieMuxData;
use crate::helpers::TheWeaponStore;
use crate::object::die::{
    parse_death_type_flags_tokens, parse_object_status_mask_tokens,
    parse_veterancy_level_flags_tokens,
};
use crate::object::drawable::DrawableArcExt;
use crate::object::{Object, ObjectArcExt, ObjectStatusTypes};
use crate::weapon::{WeaponStore, WeaponTemplate};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleData as EngineModuleData, ModuleDataHandle, ModuleDataView, NameKeyType};

// Constants
const BEGIN_MIDPOINT_RATIO: Real = 0.35;
const END_MIDPOINT_RATIO: Real = 0.65;

/// Slow death phase types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlowDeathPhaseType {
    Initial = 0,
    Midpoint,
    Final,
}

impl SlowDeathPhaseType {
    pub const COUNT: usize = 3;

    pub fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(SlowDeathPhaseType::Initial),
            1 => Some(SlowDeathPhaseType::Midpoint),
            2 => Some(SlowDeathPhaseType::Final),
            _ => None,
        }
    }

    pub fn to_index(self) -> usize {
        self as usize
    }
}

/// Module data for SlowDeathBehavior
#[derive(Debug, Clone)]
pub struct SlowDeathBehaviorModuleData {
    // The one inherited Behavior metadata owner, shared by SlowDeath subclasses.
    pub base: BehaviorModuleData,
    pub die_mux_data: DieMuxData,
    pub sink_rate: Real,
    pub probability_modifier: Int,
    pub modifier_bonus_per_overkill_percent: Real,
    pub sink_delay: UnsignedInt,
    pub sink_delay_variance: UnsignedInt,
    pub destruction_altitude: Real,
    pub destruction_delay: UnsignedInt,
    pub destruction_delay_variance: UnsignedInt,
    pub fx: [Vec<Option<FXList>>; SlowDeathPhaseType::COUNT],
    pub ocls: [Vec<Option<Arc<ObjectCreationList>>>; SlowDeathPhaseType::COUNT],
    pub weapons: [Vec<Option<Arc<WeaponTemplate>>>; SlowDeathPhaseType::COUNT],
    pub fling_force: Real,
    pub fling_force_variance: Real,
    pub fling_pitch: Real,
    pub fling_pitch_variance: Real,
    pub mask_of_loaded_effects: Byte,
}

impl ModuleData for SlowDeathBehaviorModuleData {}

impl Snapshotable for SlowDeathBehaviorModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        let mut sink_rate = self.sink_rate;
        xfer.xfer_real(&mut sink_rate).map_err(|e| e.to_string())?;
        let mut probability_modifier = self.probability_modifier;
        xfer.xfer_int(&mut probability_modifier)
            .map_err(|e| e.to_string())?;
        let mut modifier_bonus_per_overkill_percent = self.modifier_bonus_per_overkill_percent;
        xfer.xfer_real(&mut modifier_bonus_per_overkill_percent)
            .map_err(|e| e.to_string())?;
        let mut sink_delay = self.sink_delay;
        xfer.xfer_unsigned_int(&mut sink_delay)
            .map_err(|e| e.to_string())?;
        let mut sink_delay_variance = self.sink_delay_variance;
        xfer.xfer_unsigned_int(&mut sink_delay_variance)
            .map_err(|e| e.to_string())?;
        let mut destruction_altitude = self.destruction_altitude;
        xfer.xfer_real(&mut destruction_altitude)
            .map_err(|e| e.to_string())?;
        let mut destruction_delay = self.destruction_delay;
        xfer.xfer_unsigned_int(&mut destruction_delay)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.sink_rate)
            .map_err(|e| e.to_string())?;
        xfer.xfer_int(&mut self.probability_modifier)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.modifier_bonus_per_overkill_percent)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.sink_delay)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.sink_delay_variance)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.destruction_altitude)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.destruction_delay)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.destruction_delay_variance)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.fling_force)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.fling_force_variance)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.fling_pitch)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.fling_pitch_variance)
            .map_err(|e| e.to_string())?;
        let mut mask = self.mask_of_loaded_effects as i8;
        xfer.xfer_byte(&mut mask).map_err(|e| e.to_string())?;
        if xfer.get_xfer_mode() == game_engine::common::system::xfer::XferMode::Load {
            self.mask_of_loaded_effects = mask as u8;
        }
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl EngineModuleData for SlowDeathBehaviorModuleData {
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl SlowDeathBehaviorModuleData {
    // Effect mask flags
    pub const HAS_FX: u8 = 1;
    pub const HAS_OCL: u8 = 2;
    pub const HAS_WEAPON: u8 = 4;
    pub const HAS_NON_LOD_EFFECTS: u8 = Self::HAS_OCL | Self::HAS_WEAPON;

    pub fn new() -> Self {
        Self {
            base: BehaviorModuleData::new(),
            die_mux_data: DieMuxData::default(),
            sink_rate: 0.0,
            probability_modifier: 10,
            modifier_bonus_per_overkill_percent: 0.0,
            sink_delay: 0,
            sink_delay_variance: 0,
            destruction_delay: 0,
            destruction_delay_variance: 0,
            destruction_altitude: -10.0,
            fx: Default::default(),
            ocls: Default::default(),
            weapons: Default::default(),
            fling_force: 0.0,
            fling_force_variance: 0.0,
            fling_pitch: 0.0,
            fling_pitch_variance: 0.0,
            mask_of_loaded_effects: 0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SLOW_DEATH_BEHAVIOR_FIELDS)
    }

    pub fn has_non_lod_effects(&self) -> bool {
        (self.mask_of_loaded_effects & Self::HAS_NON_LOD_EFFECTS) != 0
    }
}

fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_slow_death_phase(token: &str) -> Option<SlowDeathPhaseType> {
    match token.to_ascii_uppercase().as_str() {
        "INITIAL" => Some(SlowDeathPhaseType::Initial),
        "MIDPOINT" => Some(SlowDeathPhaseType::Midpoint),
        "FINAL" => Some(SlowDeathPhaseType::Final),
        _ => None,
    }
}

pub(crate) fn parse_fx(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ SlowDeathBehavior.cpp:62-72 parseFX — push every token, including null
    // finds, so empty slots still occupy the random distribution.
    let phase_token = tokens.first().ok_or(INIError::InvalidData)?;
    let Some(phase) = parse_slow_death_phase(phase_token) else {
        return Err(INIError::InvalidData);
    };
    for token in tokens.iter().skip(1) {
        let name = token.trim();
        if name.is_empty() {
            continue;
        }
        let fx = TheFXListStore::find_fx_list(name);
        if fx.is_some() {
            data.mask_of_loaded_effects |= SlowDeathBehaviorModuleData::HAS_FX;
        }
        data.fx[phase.to_index()].push(fx);
    }
    Ok(())
}

pub(crate) fn parse_ocl(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ SlowDeathBehavior.cpp:76-86 parseOCL — null finds still occupy a slot.
    let phase_token = tokens.first().ok_or(INIError::InvalidData)?;
    let Some(phase) = parse_slow_death_phase(phase_token) else {
        return Err(INIError::InvalidData);
    };
    for token in tokens.iter().skip(1) {
        let name = token.trim();
        if name.is_empty() {
            continue;
        }
        let ocl = TheObjectCreationListStore::find_object_creation_list(name);
        if ocl.is_some() {
            data.mask_of_loaded_effects |= SlowDeathBehaviorModuleData::HAS_OCL;
        }
        data.ocls[phase.to_index()].push(ocl);
    }
    Ok(())
}

pub(crate) fn parse_weapon(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ SlowDeathBehavior.cpp:90-100 parseWeapon — null finds still occupy a slot.
    let phase_token = tokens.first().ok_or(INIError::InvalidData)?;
    let Some(phase) = parse_slow_death_phase(phase_token) else {
        return Err(INIError::InvalidData);
    };
    for token in tokens.iter().skip(1) {
        let name = token.trim();
        if name.is_empty() {
            continue;
        }
        let weapon = with_weapon_store(|store| store.find_weapon_template(name).cloned())
            .ok()
            .flatten();
        if weapon.is_some() {
            data.mask_of_loaded_effects |= SlowDeathBehaviorModuleData::HAS_WEAPON;
        }
        data.weapons[phase.to_index()].push(weapon);
    }
    Ok(())
}

pub(crate) fn parse_sink_rate(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    // C++ SlowDeathBehavior.cpp:110 uses parseVelocityReal (units/second).
    data.sink_rate = INI::parse_velocity_real(token)?;
    Ok(())
}

pub(crate) fn parse_probability_modifier(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.probability_modifier = INI::parse_int(token)?;
    Ok(())
}

pub(crate) fn parse_modifier_bonus_per_overkill_percent(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.modifier_bonus_per_overkill_percent = INI::parse_percent_to_real(token)?;
    Ok(())
}

pub(crate) fn parse_sink_delay(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.sink_delay = parse_duration_frames(tokens)?;
    Ok(())
}

pub(crate) fn parse_sink_delay_variance(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.sink_delay_variance = parse_duration_frames(tokens)?;
    Ok(())
}

pub(crate) fn parse_destruction_delay(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.destruction_delay = parse_duration_frames(tokens)?;
    Ok(())
}

pub(crate) fn parse_destruction_delay_variance(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.destruction_delay_variance = parse_duration_frames(tokens)?;
    Ok(())
}

pub(crate) fn parse_destruction_altitude(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.destruction_altitude = INI::parse_real(token)?;
    Ok(())
}

pub(crate) fn parse_fling_force(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.fling_force = INI::parse_real(token)?;
    Ok(())
}

pub(crate) fn parse_fling_force_variance(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.fling_force_variance = INI::parse_real(token)?;
    Ok(())
}

pub(crate) fn parse_fling_pitch(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.fling_pitch = INI::parse_angle_real(token)?;
    Ok(())
}

pub(crate) fn parse_fling_pitch_variance(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.fling_pitch_variance = INI::parse_angle_real(token)?;
    Ok(())
}

pub(crate) fn parse_death_types(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.death_types = parse_death_type_flags_tokens(tokens)?;
    Ok(())
}

pub(crate) fn parse_veterancy_levels(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.veterancy_levels = parse_veterancy_level_flags_tokens(tokens)?;
    Ok(())
}

pub(crate) fn parse_exempt_status(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.exempt_status = parse_object_status_mask_tokens(tokens)?;
    Ok(())
}

pub(crate) fn parse_required_status(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.required_status = parse_object_status_mask_tokens(tokens)?;
    Ok(())
}

pub(super) const SLOW_DEATH_BEHAVIOR_FIELDS: &[FieldParse<SlowDeathBehaviorModuleData>] = &[
    FieldParse {
        token: "SinkRate",
        parse: parse_sink_rate,
    },
    FieldParse {
        token: "ProbabilityModifier",
        parse: parse_probability_modifier,
    },
    FieldParse {
        token: "ModifierBonusPerOverkillPercent",
        parse: parse_modifier_bonus_per_overkill_percent,
    },
    FieldParse {
        token: "SinkDelay",
        parse: parse_sink_delay,
    },
    FieldParse {
        token: "SinkDelayVariance",
        parse: parse_sink_delay_variance,
    },
    FieldParse {
        token: "DestructionDelay",
        parse: parse_destruction_delay,
    },
    FieldParse {
        token: "DestructionDelayVariance",
        parse: parse_destruction_delay_variance,
    },
    FieldParse {
        token: "DestructionAltitude",
        parse: parse_destruction_altitude,
    },
    FieldParse {
        token: "FX",
        parse: parse_fx,
    },
    FieldParse {
        token: "OCL",
        parse: parse_ocl,
    },
    FieldParse {
        token: "Weapon",
        parse: parse_weapon,
    },
    FieldParse {
        token: "FlingForce",
        parse: parse_fling_force,
    },
    FieldParse {
        token: "FlingForceVariance",
        parse: parse_fling_force_variance,
    },
    FieldParse {
        token: "FlingPitch",
        parse: parse_fling_pitch,
    },
    FieldParse {
        token: "FlingPitchVariance",
        parse: parse_fling_pitch_variance,
    },
    FieldParse {
        token: "DeathTypes",
        parse: parse_death_types,
    },
    FieldParse {
        token: "VeterancyLevels",
        parse: parse_veterancy_levels,
    },
    FieldParse {
        token: "ExemptStatus",
        parse: parse_exempt_status,
    },
    FieldParse {
        token: "RequiredStatus",
        parse: parse_required_status,
    },
];

/// Interface for slow death behavior
pub trait SlowDeathBehaviorInterface: Send + Sync {
    fn begin_slow_death(
        &mut self,
        damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn get_probability_modifier(&self, damage_info: &DamageInfo) -> Int;
    fn is_die_applicable(&self, damage_info: &DamageInfo) -> bool;
}

/// Scheduler identity for C++ `UpdateModule::setWakeFrame` (this module only).
#[derive(Default)]
struct BoundUpdateModule(Option<UpdateModulePtr>);

impl std::fmt::Debug for BoundUpdateModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoundUpdateModule")
            .field("bound", &self.0.is_some())
            .finish()
    }
}

/// Main SlowDeathBehavior implementation
pub struct SlowDeathBehavior {
    // Base module data
    object_id: ObjectID,
    module_data: ModuleDataView<SlowDeathBehaviorModuleData>,

    // State tracking
    next_call_frame_and_phase: UnsignedInt,
    flags: UnsignedInt,
    sink_frame: UnsignedInt,
    midpoint_frame: UnsignedInt,
    destruction_frame: UnsignedInt,
    accelerated_time_scale: Real,
    update_proxy: BoundUpdateModule,
}

impl std::fmt::Debug for SlowDeathBehavior {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlowDeathBehavior").field("object_id", &self.object_id).finish()
    }
}

impl SlowDeathBehavior {
    // Flag bits
    const SLOW_DEATH_ACTIVATED: u32 = 0;
    const MIDPOINT_EXECUTED: u32 = 1;
    const FLUNG_INTO_AIR: u32 = 2;
    const BOUNCED: u32 = 3;

    pub fn new(
        thing: Arc<RwLock<Object>>,
        module_data: ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let object_id = thing.read().ok().map(|g| g.get_id()).unwrap_or(INVALID_ID);
        Self::new_with_object_id(object_id, module_data)
    }

    pub fn new_with_object_id(
        object_id: ObjectID,
        module_data: ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<SlowDeathBehaviorModuleData>() {
            return Err("Invalid module data type".into());
        }
        let view = ModuleDataView::new(module_data, |data| {
            data.as_any().downcast_ref::<SlowDeathBehaviorModuleData>().expect("SlowDeathBehavior module data")
        });
        Self::new_with_object_id_and_view(object_id, view)
    }

    pub fn new_with_view(
        thing: Arc<RwLock<Object>>,
        module_data: ModuleDataView<SlowDeathBehaviorModuleData>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let object_id = thing.read().ok().map(|g| g.get_id()).unwrap_or(INVALID_ID);
        Self::new_with_object_id_and_view(object_id, module_data)
    }

    pub fn new_with_object_id_and_view(
        object_id: ObjectID,
        module_data: ModuleDataView<SlowDeathBehaviorModuleData>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if module_data.read().probability_modifier < 1 {
            return Err("ProbabilityModifier must be >= 1".into());
        }

        Ok(Self {
            object_id,
            module_data,
            next_call_frame_and_phase: 0,
            flags: 0,
            sink_frame: 0,
            midpoint_frame: 0,
            destruction_frame: 0,
            accelerated_time_scale: 1.0,
            update_proxy: BoundUpdateModule(None),
        })
    }

    pub fn set_object(&mut self, object: Arc<RwLock<Object>>) {
        self.object_id = object.read().ok().map(|g| g.get_id()).unwrap_or(INVALID_ID);
    }

    pub fn set_object_id(&mut self, object_id: ObjectID) {
        self.object_id = object_id;
    }

    /// Bind the sleepy-heap `UpdateModulePtr` created for this instance.
    /// C++ `UpdateModule::setWakeFrame` wakes `this` only (UpdateModule.cpp:61-64).
    pub(crate) fn bind_update_proxy(&mut self, proxy: UpdateModulePtr) {
        self.update_proxy = BoundUpdateModule(Some(proxy));
    }

    fn wake_this_module_only(&mut self, sleep_time: UpdateSleepTime) {
        let now = TheGameLogic::get_frame();
        let wake_frame = match sleep_time {
            UpdateSleepTime::None => 0,
            UpdateSleepTime::Forever => UpdateSleepTime::Forever.to_u32(),
            UpdateSleepTime::Frames(frames) => now.saturating_add(frames),
        };
        self.next_call_frame_and_phase = wake_frame;
        let Some(proxy) = self.update_proxy.0.clone() else {
            return;
        };
        let _ =
            crate::helpers::TheGameLogic::register_update_module(self.object_id, proxy, wake_frame);
    }

    fn destroy_owner(&self) {
        // C++ SlowDeathBehavior.cpp uses TheGameLogic->destroyObject (full teardown).
        let _ = crate::helpers::TheGameLogic::destroy_object_by_id(self.get_object_id());
    }

    fn get_object_id(&self) -> ObjectID {
        self.object_id
    }

    fn with_object<R>(
        &self,
        f: impl FnOnce(&Object) -> R,
    ) -> Result<R, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 413: empty dual-world → Err.
        if dual_world_registry_unavailable() {
            return Err("Object not found".into());
        }

        let id = self.get_object_id();
        if id == INVALID_ID {
            return Err("Object not set".into());
        }
        crate::object::registry::OBJECT_REGISTRY
            .with_object(id, f)
            .ok_or_else(|| "Object not found".into())
    }

    fn with_object_mut<R>(
        &self,
        f: impl FnOnce(&mut Object) -> R,
    ) -> Result<R, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 413: empty dual-world → Err.
        if dual_world_registry_unavailable() {
            return Err("Object not found".into());
        }

        let id = self.get_object_id();
        if id == INVALID_ID {
            return Err("Object not set".into());
        }
        crate::object::registry::OBJECT_REGISTRY
            .with_object_mut(id, f)
            .ok_or_else(|| "Object not found".into())
    }

    fn get_object(&self) -> Result<Arc<RwLock<Object>>, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 413: empty dual-world → Err.
        if dual_world_registry_unavailable() {
            return Err("Object not found".into());
        }

        let id = self.get_object_id();
        if id == INVALID_ID {
            return Err("Object not set".into());
        }
        crate::helpers::TheGameLogic::find_object_by_id(id)
            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
            .ok_or_else(|| "Object not found".into())
    }

    pub(crate) fn is_slow_death_activated(&self) -> bool {
        (self.flags & (1 << Self::SLOW_DEATH_ACTIVATED)) != 0
    }

    #[allow(dead_code)]
    fn get_destruction_frame(&self) -> UnsignedInt {
        self.destruction_frame
    }

    /// Execute FX, OCLs, and weapons for a specific death phase
    /// (Matches C++ SlowDeathBehavior::doPhaseStuff at line 315)
    fn do_phase_stuff(
        &mut self,
        phase: SlowDeathPhaseType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let module_data = self.module_data.clone();
        let data = module_data.read();

        // Early exit if no effects (C++ line 320-321)
        if data.mask_of_loaded_effects == 0 {
            return Ok(());
        }

        let phase_index = phase.to_index();
        let object_id = self.get_object_id();
        let position = self.with_object(|obj| *obj.get_position())?;

        // Execute FX list if present (C++ lines 323-331). Null slots stay in the
        // distribution; C++ FXList::doFXObj no-ops a null pointer.
        let fx_list = &data.fx[phase_index];
        if !fx_list.is_empty() {
            let idx = GameLogicRandomValue(0, fx_list.len() as Int - 1) as usize;
            if let Some(Some(fx)) = fx_list.get(idx) {
                // Matches C++ SlowDeathBehavior.cpp:330 - FXList::doFXObj(fxl, getObject(), NULL)
                if let Err(e) = fx.do_fx_obj_ids(object_id, None, None) {
                    log::warn!("Failed to execute FX for phase {:?}: {}", phase, e);
                }
            }
        }

        // Execute OCL if present (C++ lines 333-341)
        let ocl_list = &data.ocls[phase_index];
        if !ocl_list.is_empty() {
            let idx = GameLogicRandomValue(0, ocl_list.len() as Int - 1) as usize;
            if let Some(Some(ocl)) = ocl_list.get(idx) {
                // Matches C++ SlowDeathBehavior.cpp:340 - ObjectCreationList::create(ocl, getObject(), NULL)
                if let Err(e) = ocl.create_at_position(&position, object_id) {
                    log::warn!("Failed to execute OCL for phase {:?}: {}", phase, e);
                }
            }
        }

        // Execute weapon if present (C++ lines 343-354)
        let weapon_list = &data.weapons[phase_index];
        if !weapon_list.is_empty() {
            let idx = GameLogicRandomValue(0, weapon_list.len() as Int - 1) as usize;
            if let Some(Some(weapon)) = weapon_list.get(idx) {
                // Matches C++ SlowDeathBehavior.cpp:352 - TheWeaponStore->createAndFireTempWeapon(...)
                if let Some(weapon_store) = TheWeaponStore::get() {
                    if let Err(e) = weapon_store
                        .create_and_fire_temp_weapon_at_pos(weapon, object_id, &position)
                    {
                        log::warn!("Failed to fire weapon for phase {:?}: {}", phase, e);
                    }
                }
            }
        }

        Ok(())
    }

    /// Calculate random force for flinging objects
    fn calc_random_force(
        min_mag: Real,
        max_mag: Real,
        min_pitch: Real,
        max_pitch: Real,
    ) -> Coord3D {
        let angle = GameLogicRandomValueReal(-PI, PI);
        let pitch = GameLogicRandomValueReal(min_pitch, max_pitch);
        let magnitude = GameLogicRandomValueReal(min_mag, max_mag);

        let x = magnitude * pitch.cos() * angle.cos();
        let y = magnitude * pitch.cos() * angle.sin();
        let z = magnitude * pitch.sin();

        Coord3D::new(x, y, z)
    }
}

impl UpdateModuleInterface for SlowDeathBehavior {
    /// Update the slow death behavior each frame
    /// (Matches C++ SlowDeathBehavior::update at line 359)
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 413: empty dual-world → Forever.
        if dual_world_registry_unavailable() {
            return Ok(UPDATE_SLEEP_FOREVER);
        }

        // Assert that slow death is activated (C++ line 362)
        if !self.is_slow_death_activated() {
            return Err("SlowDeathBehavior::update called when not activated".into());
        }

        let module_data = self.module_data.clone();
        let data = module_data.read();
        // Get current time scale from LOD manager (C++ line 367)
        let time_scale = TheGameLODManager::get_slow_death_scale();

        // Check if we need to adjust timing due to LOD changes (C++ lines 370-385)
        if time_scale != 1.0 && self.accelerated_time_scale == 1.0 && !data.has_non_lod_effects() {
            if time_scale == 0.0 {
                // Instant death - destroy immediately (C++ line 377)
                self.destroy_owner();
                return Ok(UPDATE_SLEEP_NONE);
            }

            // Adjust frame timings for new time scale
            self.sink_frame = ((self.sink_frame as Real) * time_scale) as UnsignedInt;
            self.midpoint_frame = ((self.midpoint_frame as Real) * time_scale) as UnsignedInt;
            self.destruction_frame = ((self.destruction_frame as Real) * time_scale) as UnsignedInt;
            self.accelerated_time_scale = time_scale;
        }

        let now = TheGameLogic::get_frame();

        // Handle flung objects (C++ lines 390-429)
        if (self.flags & (1 << Self::FLUNG_INTO_AIR)) != 0 {
            if (self.flags & (1 << Self::BOUNCED)) == 0 {
                // Keep extending timers while airborne
                self.sink_frame += 1;
                self.midpoint_frame += 1;
                self.destruction_frame += 1;

                let sink_rate = data.sink_rate;
                let outcome = self.with_object_mut(
                    |obj_write| -> Result<u8, Box<dyn std::error::Error + Send + Sync>> {
                        // C++ SlowDeathBehavior.cpp:397-424 — landing sets BOUNCED then
                        // still runs the tree-snag check on the same frame.
                        let mut bounced = false;
                        if !obj_write.is_above_terrain() {
                            obj_write.clear_and_set_model_condition_flags(
                                MAKE_MODELCONDITION_MASK!(MODELCONDITION_EXPLODED_FLAILING),
                                MAKE_MODELCONDITION_MASK!(MODELCONDITION_EXPLODED_BOUNCING),
                            )?;
                            bounced = true;
                        }

                        if let Some(physics) = obj_write.get_physics() {
                            let tree_id = physics.get_last_collidee();
                            if tree_id != INVALID_ID {
                                if let Some(tree) = TheGameLogic::find_object_by_id(tree_id) {
                                    if tree.is_kind_of(KindOf::Shrubbery) {
                                        obj_write.set_disabled(DisabledType::Held);
                                        obj_write.clear_model_condition_flags(
                                            MAKE_MODELCONDITION_MASK!(
                                                MODELCONDITION_EXPLODED_FLAILING
                                            ),
                                        )?;
                                        obj_write.clear_model_condition_flags(
                                            MAKE_MODELCONDITION_MASK!(
                                                MODELCONDITION_EXPLODED_BOUNCING
                                            ),
                                        )?;
                                        obj_write.set_model_condition_flags(
                                            MAKE_MODELCONDITION_MASK!(MODELCONDITION_PARACHUTING),
                                        )?;

                                        let mut pos = *obj_write.get_position();
                                        pos.z -= sink_rate * 50.0;
                                        obj_write.set_position(&pos)?;

                                        if !obj_write.is_above_terrain() {
                                            return Ok(2); // destroy
                                        }
                                    }
                                }
                            }
                        }
                        if bounced { Ok(1) } else { Ok(0) }
                    },
                )??;

                match outcome {
                    1 => self.flags |= 1 << Self::BOUNCED,
                    2 => {
                        self.destroy_owner();
                        return Ok(UPDATE_SLEEP_NONE);
                    }
                    _ => {}
                }
            }
        }

        // Handle sinking (C++ lines 431-438)
        if now >= self.sink_frame && data.sink_rate > 0.0 {
            let sink_delta = data.sink_rate / self.accelerated_time_scale;
            let _ = self.with_object_mut(|obj_write| {
                // Disable physics so we can control the sink
                obj_write.set_disabled(DisabledType::Held);

                // Sink the object
                let mut pos = *obj_write.get_position();
                pos.z -= sink_delta;
                obj_write.set_position(&pos)
            })??;
        }

        drop(data);
        // Handle midpoint effects (C++ lines 440-444)
        if now >= self.midpoint_frame && (self.flags & (1 << Self::MIDPOINT_EXECUTED)) == 0 {
            self.do_phase_stuff(SlowDeathPhaseType::Midpoint)?;
            self.flags |= 1 << Self::MIDPOINT_EXECUTED;
        }

        // Handle final destruction (C++ lines 446-450)
        if now >= self.destruction_frame {
            self.do_phase_stuff(SlowDeathPhaseType::Final)?;
            // Matches C++ line 449: TheGameLogic->destroyObject(obj)
            self.destroy_owner();
            return Ok(UPDATE_SLEEP_NONE);
        }

        Ok(UPDATE_SLEEP_NONE)
    }

    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        // C++ SlowDeathBehavior.h:124 getDisabledTypesToProcess = DISABLEDMASK_ALL
        DisabledMaskType::all()
    }
}

impl DieModuleInterface for SlowDeathBehavior {
    /// Called when object dies - selects which slow death behavior to use
    /// (Matches C++ SlowDeathBehavior::onDie at line 456)
    fn on_die(
        &mut self,
        damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Check if this die module is applicable (C++ lines 460-461)
        if !self.is_die_applicable(damage_info) {
            return Ok(());
        }

        let already_dead = self.with_object_mut(|obj_write| {
            if let Some(ai) = obj_write.get_ai_update_interface() {
                if ai.is_ai_in_dead_state() {
                    return true;
                }
                ai.mark_as_dead();
            }
            // Deselect this unit for all players (C++ line 473)
            let _ = crate::helpers::TheGameLogic::deselect_object(
                obj_write,
                crate::common::PLAYERMASK_ALL,
                true,
            );
            false
        })?;
        if already_dead {
            return Ok(());
        }

        // C++ SlowDeathBehavior.cpp:475-499 walks getBehaviorModules() /
        // getSlowDeathBehaviorInterface(). TemplateModuleBehavior does not
        // forward that interface, so walk ModuleEntry handles (try_lock so we
        // do not deadlock on the ModuleEntry already held by on_die).
        let handles = self
            .with_object(|obj| obj.behavior_modules())
            .map_err(|e| format!("Lock error: {e}"))?;

        let mut total_probability: Int = 0;
        let mut saw_locked_self = false;
        for handle in &handles {
            let added = handle.try_with_module(|module| {
                if let Some(other) = (module as &mut dyn Any).downcast_mut::<SlowDeathBehavior>() {
                    if other.is_die_applicable(damage_info) {
                        other.get_probability_modifier(damage_info)
                    } else {
                        0
                    }
                } else {
                    0
                }
            });
            match added {
                Some(modifier) => total_probability += modifier,
                None if !saw_locked_self => {
                    saw_locked_self = true;
                    if self.is_die_applicable(damage_info) {
                        total_probability += self.get_probability_modifier(damage_info);
                    }
                }
                None => {}
            }
        }

        if total_probability <= 0 {
            return Err("No valid slow death behaviors found".into());
        }

        let mut roll = GameLogicRandomValue(1, total_probability);
        let mut saw_locked_self = false;

        for handle in &handles {
            let picked = handle.try_with_module(|module| {
                if let Some(other) = (module as &mut dyn Any).downcast_mut::<SlowDeathBehavior>() {
                    if other.is_die_applicable(damage_info) {
                        roll -= other.get_probability_modifier(damage_info);
                        roll <= 0
                    } else {
                        false
                    }
                } else {
                    false
                }
            });
            match picked {
                Some(true) => {
                    // Started inside the unlocked module.
                    // Re-enter only to call begin; the roll already selected it.
                    let mut result = Ok(());
                    let _ = handle.try_with_module(|module| {
                        if let Some(other) =
                            (module as &mut dyn Any).downcast_mut::<SlowDeathBehavior>()
                        {
                            result = other.begin_slow_death(damage_info);
                        }
                    });
                    return result;
                }
                Some(false) => {}
                None if !saw_locked_self => {
                    saw_locked_self = true;
                    if self.is_die_applicable(damage_info) {
                        roll -= self.get_probability_modifier(damage_info);
                        if roll <= 0 {
                            return self.begin_slow_death(damage_info);
                        }
                    }
                }
                None => {}
            }
        }

        // Should never reach here (C++ line 504)
        Err("Failed to select slow death behavior".into())
    }
}

impl BehaviorModuleInterface for SlowDeathBehavior {
    fn get_interface_mask() -> u32 {
        // C++ SlowDeathBehavior.h:115 UpdateModule | MODULEINTERFACE_DIE
        MODULEINTERFACE_UPDATE | MODULEINTERFACE_DIE
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(self)
    }

    fn get_slow_death_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn ModuleSlowDeathBehaviorInterface> {
        Some(self)
    }
}

impl ModuleSlowDeathBehaviorInterface for SlowDeathBehavior {
    fn is_slow_death_active(&self) -> bool {
        self.is_slow_death_activated()
    }

    /// Begin the slow death sequence
    /// (Matches C++ SlowDeathBehavior::beginSlowDeath at line 191)
    fn begin_slow_death(
        &mut self,
        damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let _ = damage_info;
        if self.is_slow_death_activated() {
            return Ok(());
        }

        let module_data = self.module_data.clone();
        let data = module_data.read();
        let sink_rate = data.sink_rate;
        let (is_infantry, is_hulk) = self.with_object(|obj| {
            (
                obj.is_kind_of(KindOf::Infantry),
                obj.is_kind_of(KindOf::Hulk),
            )
        })?;

        // Handle infantry sinking - disable shadow decals (C++ lines 198-212)
        if sink_rate > 0.0 && is_infantry {
            let _ = self.with_object_mut(|obj_write| {
                if let Some(drawable) = obj_write.get_drawable() {
                    drawable.set_shadows_enabled(false);
                    drawable.set_terrain_decal_fade_target(0.0, -0.2);
                }
            })?;
        }

        // Get LOD time scale (C++ line 216)
        let time_scale = TheGameLODManager::get_slow_death_scale();
        self.accelerated_time_scale = 1.0;

        // Check for instant death (C++ lines 219-224)
        if time_scale == 0.0 && !data.has_non_lod_effects() {
            self.destroy_owner();
            return Ok(());
        }

        let now = TheGameLogic::get_frame();

        // Calculate timing - check for hulk lifetime override (C++ lines 228-243)
        if is_hulk && TheGameLogic::get_hulk_max_lifetime_override() != -1 {
            // Scripts want hulks gone quickly
            self.sink_frame = now + 1;
            self.midpoint_frame = now + (LOGICFRAMES_PER_SECOND / 2) + 1;
            self.destruction_frame = now + LOGICFRAMES_PER_SECOND + 1;
            self.accelerated_time_scale = 1.0;
        } else {
            // Normal timing calculation with variance
            let sink_delay = (time_scale
                * (data.sink_delay as Int
                    + GameLogicRandomValue(0, data.sink_delay_variance as Int))
                    as Real) as UnsignedInt;
            let destruction_delay = (time_scale
                * (data.destruction_delay as Int
                    + GameLogicRandomValue(0, data.destruction_delay_variance as Int))
                    as Real) as UnsignedInt;

            self.sink_frame = now + sink_delay;
            self.destruction_frame = now + destruction_delay;
            self.midpoint_frame = now
                + (GameLogicRandomValue(
                    (BEGIN_MIDPOINT_RATIO * destruction_delay as Real) as Int,
                    (END_MIDPOINT_RATIO * destruction_delay as Real) as Int,
                ) as UnsignedInt);
            self.accelerated_time_scale = time_scale;
        }

        // Handle fling force (C++ lines 247-301)
        let mut flung = false;
        if data.fling_force > 0.0 {
            let fling_force = data.fling_force;
            let fling_force_var = data.fling_force_variance;
            let fling_pitch = data.fling_pitch;
            let fling_pitch_var = data.fling_pitch_variance;
            flung = self.with_object_mut(
                |obj_write| -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
                    if obj_write.is_disabled_by_type(DisabledType::Held) {
                        let mut handled = false;
                        if let Some(result) = obj_write
                            .with_slaved_update_interface(|slaved| slaved.on_slaver_die(None))
                        {
                            let _ = result;
                            handled = true;
                        }

                        if !handled {
                            if let Some(mut slave_module) =
                                obj_write.find_update_behavior("SlavedUpdate")
                            {
                                if let Ok(mut slave_guard) = slave_module.access() {
                                    if let Some(slaved) = slave_guard.get_slaved_update_interface()
                                    {
                                        let _ = slaved.on_slaver_die(None);
                                    }
                                }
                            }
                        }
                    }

                    if let Some(physics) = obj_write.get_physics_mut() {
                        const MIN_ALTITUDE: Real = 1.0;
                        let altitude = obj_write.get_height_above_terrain();
                        if altitude < MIN_ALTITUDE {
                            let mut pos = *obj_write.get_position();
                            pos.z += MIN_ALTITUDE;
                            obj_write.set_position(&pos)?;
                        }

                        let force = Self::calc_random_force(
                            fling_force,
                            fling_force + fling_force_var,
                            fling_pitch,
                            fling_pitch + fling_pitch_var,
                        );

                        physics.set_allow_to_fall(true);
                        physics.apply_force(&force);
                        physics.set_extra_bounciness(-1.0);
                        physics.set_extra_friction(-3.0 * SECONDS_PER_LOGICFRAME_REAL);
                        physics.set_allow_bouncing(true);

                        let orientation = force.y.atan2(force.x);
                        physics.set_angles_on_object(obj_write, orientation, 0.0, 0.0);
                        obj_write.set_model_condition_flags(MAKE_MODELCONDITION_MASK!(
                            MODELCONDITION_EXPLODED_FLAILING
                        ))?;
                        return Ok(true);
                    }
                    Ok(false)
                },
            )??;
            if flung {
                self.flags |= 1 << Self::FLUNG_INTO_AIR;
            }
        }

        let when_to_wake = self
            .sink_frame
            .min(self.destruction_frame)
            .min(self.midpoint_frame);

        // C++ UpdateModule.cpp:61-64 setWakeFrame wakes only this module.
        if data.fling_force > 0.0 {
            self.wake_this_module_only(UPDATE_SLEEP_NONE);
        } else {
            // C++ line 300: setWakeFrame(obj, UPDATE_SLEEP(whenToWakeTime))
            let sleep_time = UpdateSleepTime::Frames(when_to_wake.saturating_sub(now));
            self.wake_this_module_only(sleep_time);
        }

        drop(data);
        // Mark as activated
        self.flags |= 1 << Self::SLOW_DEATH_ACTIVATED;

        // Execute initial phase effects (C++ line 308)
        self.do_phase_stuff(SlowDeathPhaseType::Initial)?;

        Ok(())
    }

    /// Calculate probability modifier based on overkill
    /// (Matches C++ SlowDeathBehavior::getProbabilityModifier at line 158)
    fn get_probability_modifier(&self, damage_info: &DamageInfo) -> Int {
        let max_health = match self.with_object(|obj_read| {
            if let Some(body_arc) = obj_read.get_body_module() {
                if let Ok(body_guard) = body_arc.lock() {
                    body_guard.get_max_health()
                } else {
                    1.0
                }
            } else {
                1.0
            }
        }) {
            Ok(h) => h,
            Err(_) => return self.module_data.read().probability_modifier,
        };

        // Calculate overkill percentage (C++ lines 163-165)
        let overkill_damage = (damage_info.output.actual_damage_dealt
            - damage_info.output.actual_damage_clipped) as Int;
        let overkill_percent = (overkill_damage as Real) / max_health;
        let overkill_modifier =
            (overkill_percent * self.module_data.read().modifier_bonus_per_overkill_percent) as Int;

        // Return at least 1 (C++ line 167)
        (self.module_data.read().probability_modifier + overkill_modifier).max(1)
    }

    fn is_die_applicable(&self, damage_info: &DamageInfo) -> bool {
        // Matches C++ SlowDeathBehavior.h:132 - Check die mux data applicability
        self.with_object(|obj_read| {
            self.module_data.read()
                .die_mux_data
                .is_die_applicable(obj_read, damage_info)
        })
        .unwrap_or(false)
    }

    fn get_slow_death_phase(&self) -> u32 {
        // Determine current phase based on timing
        let now = TheGameLogic::get_frame();

        if now >= self.destruction_frame {
            SlowDeathPhaseType::Final as u32
        } else if now >= self.midpoint_frame {
            SlowDeathPhaseType::Midpoint as u32
        } else {
            SlowDeathPhaseType::Initial as u32
        }
    }
}

impl Module for SlowDeathBehavior {
    fn record_scheduled_wake(
        &mut self,
        frame: u32,
        phase: game_engine::common::thing::update_module::SleepyUpdatePhase,
    ) {
        self.next_call_frame_and_phase = (frame.min(0x3fff_ffff) << 2) | phase as u32;
    }

    fn get_module_name_key(&self) -> NameKeyType {
        NameKeyGenerator::name_to_key("SlowDeathBehavior")
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.handle().read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(self.module_data.handle())
    }

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): the type *is*
    /// its own update interface. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self)
    }

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self)
    }

    /// C++ `UpdateModule` initial wake frame, reached through the typed
    /// `Module::get_initial_wake_frame()` accessor instead of the former
    /// `as_any().downcast_ref::<Self>()` chain in `initial_update_wake_frame`.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(if self.is_slow_death_activated() {
            self.next_call_frame_and_phase >> 2
        } else {
            UpdateSleepTime::Forever.to_u32()
        })
    }
}

impl Snapshotable for SlowDeathBehavior {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let _ = xfer;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("SlowDeathBehavior xfer version: {:?}", e))?;

        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;

        xfer.xfer_unsigned_int(&mut self.sink_frame)
            .map_err(|e| format!("SlowDeathBehavior xfer sink_frame: {:?}", e))?;
        xfer.xfer_unsigned_int(&mut self.midpoint_frame)
            .map_err(|e| format!("SlowDeathBehavior xfer midpoint_frame: {:?}", e))?;
        xfer.xfer_unsigned_int(&mut self.destruction_frame)
            .map_err(|e| format!("SlowDeathBehavior xfer destruction_frame: {:?}", e))?;
        xfer.xfer_real(&mut self.accelerated_time_scale)
            .map_err(|e| format!("SlowDeathBehavior xfer accelerated_time_scale: {:?}", e))?;
        xfer.xfer_unsigned_int(&mut self.flags)
            .map_err(|e| format!("SlowDeathBehavior xfer flags: {:?}", e))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slow_death_phase_type() {
        assert_eq!(
            SlowDeathPhaseType::from_index(0),
            Some(SlowDeathPhaseType::Initial)
        );
        assert_eq!(
            SlowDeathPhaseType::from_index(1),
            Some(SlowDeathPhaseType::Midpoint)
        );
        assert_eq!(
            SlowDeathPhaseType::from_index(2),
            Some(SlowDeathPhaseType::Final)
        );
        assert_eq!(SlowDeathPhaseType::from_index(3), None);

        assert_eq!(SlowDeathPhaseType::Initial.to_index(), 0);
        assert_eq!(SlowDeathPhaseType::Midpoint.to_index(), 1);
        assert_eq!(SlowDeathPhaseType::Final.to_index(), 2);
    }

    #[test]
    fn test_module_data_creation() {
        let data = SlowDeathBehaviorModuleData::new();
        assert_eq!(data.probability_modifier, 10);
        assert_eq!(data.sink_rate, 0.0);
        assert_eq!(data.destruction_altitude, -10.0);
        assert!(!data.has_non_lod_effects());
    }

    #[test]
    fn test_has_non_lod_effects() {
        let mut data = SlowDeathBehaviorModuleData::new();
        assert!(!data.has_non_lod_effects());

        data.mask_of_loaded_effects = SlowDeathBehaviorModuleData::HAS_OCL;
        assert!(data.has_non_lod_effects());

        data.mask_of_loaded_effects = SlowDeathBehaviorModuleData::HAS_WEAPON;
        assert!(data.has_non_lod_effects());

        data.mask_of_loaded_effects = SlowDeathBehaviorModuleData::HAS_FX;
        assert!(!data.has_non_lod_effects());
    }

    #[test]
    fn parse_duration_frames_accepts_duration_suffixes() {
        assert_eq!(parse_duration_frames(&["1500ms"]).expect("duration"), 45);
        assert_eq!(parse_duration_frames(&["1.5s"]).expect("duration"), 45);
    }

    #[test]
    fn parse_fx_keeps_null_slots_and_does_not_comma_split() {
        // C++ SlowDeathBehavior.cpp:62-72 — missing names still occupy the roll.
        let mut ini = INI::new();
        let mut data = SlowDeathBehaviorModuleData::new();
        parse_fx(
            &mut ini,
            &mut data,
            &["INITIAL", "DoesNotExist", "AlsoMissing"],
        )
        .expect("parse_fx");
        assert_eq!(data.fx[0].len(), 2);
        assert!(data.fx[0][0].is_none());
        assert!(data.fx[0][1].is_none());
        assert_eq!(data.mask_of_loaded_effects, 0);

        let mut comma = SlowDeathBehaviorModuleData::new();
        parse_fx(&mut ini, &mut comma, &["INITIAL", "Foo,Bar"]).expect("comma token");
        assert_eq!(
            comma.fx[0].len(),
            1,
            "C++ getNextToken does not comma-split"
        );
    }

    #[test]
    fn parse_ocl_and_weapon_keep_null_slots() {
        let mut ini = INI::new();
        let mut data = SlowDeathBehaviorModuleData::new();
        parse_ocl(&mut ini, &mut data, &["MIDPOINT", "MissingOcl"]).expect("parse_ocl");
        parse_weapon(&mut ini, &mut data, &["FINAL", "MissingWeapon"]).expect("parse_weapon");
        assert_eq!(data.ocls[1].len(), 1);
        assert!(data.ocls[1][0].is_none());
        assert_eq!(data.weapons[2].len(), 1);
        assert!(data.weapons[2][0].is_none());
        assert_eq!(data.mask_of_loaded_effects, 0);
    }

    #[test]
    fn module_reads_the_shared_definition_after_mutation() {
        let data = ModuleDataHandle::new(SlowDeathBehaviorModuleData::new());
        let sd = SlowDeathBehavior::new_with_object_id(1, data.clone()).expect("ctor");
        {
            let mut guard = data.write();
            let any: &mut dyn std::any::Any = &mut *guard;
            let definition = any.downcast_mut::<SlowDeathBehaviorModuleData>().expect("definition");
            definition.probability_modifier = 37;
            EngineModuleData::set_module_tag_name_key(definition, 42);
        }
        assert_eq!(sd.get_module_tag_name_key(), 42);
        let exposed = sd.get_module_data();
        assert_eq!(
            exposed.as_any().downcast_ref::<SlowDeathBehaviorModuleData>()
                .expect("definition").probability_modifier,
            37
        );
    }

    #[test]
    fn disabled_mask_is_all_like_cpp() {
        // C++ SlowDeathBehavior.h:124 getDisabledTypesToProcess = DISABLEDMASK_ALL
        let data = ModuleDataHandle::new(SlowDeathBehaviorModuleData::new());
        let sd = SlowDeathBehavior::new_with_object_id(1, data).expect("ctor");
        assert_eq!(
            UpdateModuleInterface::get_disabled_types_to_process(&sd),
            DisabledMaskType::all()
        );
        assert_eq!(
            SlowDeathBehavior::get_interface_mask() & MODULEINTERFACE_UPDATE,
            MODULEINTERFACE_UPDATE
        );
        assert_eq!(
            SlowDeathBehavior::get_interface_mask() & MODULEINTERFACE_DIE,
            MODULEINTERFACE_DIE
        );
    }

    #[test]
    fn wake_without_bound_proxy_does_not_wake_all_modules() {
        // C++ UpdateModule.cpp:61-64 setWakeFrame wakes only `this`.
        let data = ModuleDataHandle::new(SlowDeathBehaviorModuleData::new());
        let mut sd = SlowDeathBehavior::new_with_object_id(1, data).expect("ctor");
        sd.wake_this_module_only(UPDATE_SLEEP_NONE);
        assert!(sd.update_proxy.0.is_none());
    }
}

#[path = "slow_death_owned.rs"]
mod owned;
pub(crate) use owned::OwnedSlowBegin;
