//! CountermeasuresBehavior - Rust conversion of C++ CountermeasuresBehavior
//!
//! Handles countermeasure firing when under missile threat, and responsible
//! for diverting missiles to the flares.
//!
//! Author: Kris Morness, April 2003 (Original C++)
//! Rust conversion: 2025
//!
//! Production reachability quarantine (hq-z1ahpj.2 slice 33): this is the
//! legacy GameLogic module-stack implementation, not the Main production
//! countermeasure implementation. Main executes launch reporting through
//! `generals-sim` plus `HostCountermeasuresRegistry`, and missile diversion
//! through `generals_sim::combat::countermeasure_diversion`; production does
//! not construct legacy Object behavior modules or invoke the legacy Object
//! countermeasure interfaces. Keep it for the legacy GameLogic harnesses
//! only: the inline tests in this file, strict module-data/factory tests, and
//! legacy object-module xfer/assembly tests. Do not add production callers
//! here; migrate missing behavior to `generals-sim` instead.

use std::any::Any;
use std::collections::VecDeque;
use std::sync::{Arc, RwLock};

use super::behavior_module::{
    BehaviorModuleInterface, CountermeasuresBehaviorInterface, xfer_update_module_base_state,
};
use crate::common::xfer::XferExt;
use crate::common::{
    AsciiString, Bool, Coord3D, DisabledMaskType, FROM_CENTER_2D, ObjectID, Real, UnsignedInt,
    Vec3D, Xfer, XferVersion,
};
use crate::helpers::{
    TheGameLogic, ThePartitionManager, TheThingFactory, get_game_logic_random_value_real,
};
use crate::modules::{
    ProjectileUpdateInterface, UpdateModuleInterface, UpdateSleepTime, UpgradeModuleInterface,
};
use crate::object::{
    INVALID_ID as OBJECT_INVALID_ID, Object as GameObject, registry::OBJECT_REGISTRY,
};
use crate::upgrade::{UpgradeMask, UpgradeMux, UpgradeMuxData};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::Snapshotable;
use game_engine::common::thing::module::{
    Module as EngineModule, ModuleData as ThingModuleData, NameKeyType, Object as ModuleObject,
    Thing as ModuleThing,
};

/// Wave 328: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub type ObjectId = ObjectID;
pub const INVALID_OBJECT_ID: ObjectId = OBJECT_INVALID_ID;

pub type BehaviorResult<T> = Result<T, BehaviorError>;

/// Error types for behavior operations
#[derive(Debug, thiserror::Error)]
pub enum BehaviorError {
    #[error("Object not found: {id}")]
    ObjectNotFound { id: ObjectId },
    #[error("Invalid configuration: {message}")]
    InvalidConfig { message: String },
    #[error("Module is disabled")]
    ModuleDisabled,
    #[error("Insufficient resources")]
    InsufficientResources,
}

impl From<Box<dyn std::error::Error + Send + Sync>> for BehaviorError {
    fn from(error: Box<dyn std::error::Error + Send + Sync>) -> Self {
        Self::InvalidConfig {
            message: error.to_string(),
        }
    }
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_ascii_string(value: &str) -> Result<AsciiString, INIError> {
    Ok(AsciiString::from(&INI::parse_ascii_string(value)?))
}

fn parse_unsigned(value: &str) -> Result<UnsignedInt, INIError> {
    INI::parse_unsigned_int(value)
}

fn parse_real(value: &str) -> Result<Real, INIError> {
    INI::parse_real(value)
}

fn parse_bool(value: &str) -> Result<Bool, INIError> {
    INI::parse_bool(value)
}

fn parse_angle(value: &str) -> Result<Real, INIError> {
    INI::parse_angle_real(value)
}

fn parse_duration_frames(value: &str) -> Result<UnsignedInt, INIError> {
    INI::parse_duration_unsigned_int(value)
}

fn parse_flare_template_name_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.flare_template_name = parse_ascii_string(value)?;
    Ok(())
}

fn parse_flare_bone_base_name_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.flare_bone_base_name = parse_ascii_string(value)?;
    Ok(())
}

fn parse_volley_size_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.volley_size = parse_unsigned(value)?;
    Ok(())
}

fn parse_volley_arc_angle_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.volley_arc_angle = parse_angle(value)?;
    Ok(())
}

fn parse_volley_velocity_factor_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.volley_velocity_factor = parse_real(value)?;
    Ok(())
}

fn parse_delay_between_volleys_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.frames_between_volleys = parse_duration_frames(value)?;
    Ok(())
}

fn parse_number_of_volleys_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.number_of_volleys = parse_unsigned(value)?;
    Ok(())
}

fn parse_reload_time_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.reload_frames = parse_duration_frames(value)?;
    Ok(())
}

fn parse_evasion_rate_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.evasion_rate = INI::parse_percent_to_real(value)?;
    Ok(())
}

fn parse_must_reload_at_airfield_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.must_reload_at_airfield = parse_bool(value)?;
    Ok(())
}

fn parse_missile_decoy_delay_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.missile_decoy_frames = parse_duration_frames(value)?;
    Ok(())
}

fn parse_reaction_launch_latency_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.countermeasure_reaction_frames = parse_duration_frames(value)?;
    Ok(())
}

// C++ CountermeasuresBehavior.h:54-75 adds UpgradeMuxData's table to the
// same body. A second parser pass would begin after End and lose inheritance.
crate::impl_upgrade_mux_field_parsers!(CountermeasuresBehaviorModuleData);

const COUNTERMEASURES_BEHAVIOR_FIELDS: &[FieldParse<CountermeasuresBehaviorModuleData>] = crate::upgrade_mux_field_table!(
    FieldParse {
        token: "FlareTemplateName",
        parse: parse_flare_template_name_field,
    },
    FieldParse {
        token: "FlareBoneBaseName",
        parse: parse_flare_bone_base_name_field,
    },
    FieldParse {
        token: "VolleySize",
        parse: parse_volley_size_field,
    },
    FieldParse {
        token: "VolleyArcAngle",
        parse: parse_volley_arc_angle_field,
    },
    FieldParse {
        token: "VolleyVelocityFactor",
        parse: parse_volley_velocity_factor_field,
    },
    FieldParse {
        token: "DelayBetweenVolleys",
        parse: parse_delay_between_volleys_field,
    },
    FieldParse {
        token: "NumberOfVolleys",
        parse: parse_number_of_volleys_field,
    },
    FieldParse {
        token: "ReloadTime",
        parse: parse_reload_time_field,
    },
    FieldParse {
        token: "EvasionRate",
        parse: parse_evasion_rate_field,
    },
    FieldParse {
        token: "MustReloadAtAirfield",
        parse: parse_must_reload_at_airfield_field,
    },
    FieldParse {
        token: "MissileDecoyDelay",
        parse: parse_missile_decoy_delay_field,
    },
    FieldParse {
        token: "ReactionLaunchLatency",
        parse: parse_reaction_launch_latency_field,
    },
);

/// Minimal Update module data carrier until the shared implementation lands.
#[derive(Clone, Debug, Default)]
pub struct UpdateModuleData {
    module_tag_name_key: NameKeyType,
}

impl UpdateModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
        }
    }
}

impl ThingModuleData for UpdateModuleData {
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

impl Snapshotable for UpdateModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Configuration data for countermeasures behavior
#[derive(Debug, Clone)]
pub struct CountermeasuresBehaviorModuleData {
    pub base: UpdateModuleData,
    pub upgrade_mux_data: UpgradeMuxData,
    pub flare_template_name: AsciiString,
    pub flare_bone_base_name: AsciiString,
    pub evasion_rate: Real,
    pub volley_size: UnsignedInt,
    pub volley_arc_angle: Real,
    pub volley_velocity_factor: Real,
    pub frames_between_volleys: UnsignedInt,
    pub number_of_volleys: UnsignedInt,
    pub reload_frames: UnsignedInt,
    pub missile_decoy_frames: UnsignedInt,
    pub countermeasure_reaction_frames: UnsignedInt,
    pub must_reload_at_airfield: Bool,
}

impl CountermeasuresBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            base: UpdateModuleData::new(),
            upgrade_mux_data: UpgradeMuxData::default(),
            flare_template_name: AsciiString::default(),
            flare_bone_base_name: AsciiString::default(),
            evasion_rate: 0.0,
            volley_size: 0,
            volley_arc_angle: 0.0,
            volley_velocity_factor: 1.0,
            frames_between_volleys: 0,
            number_of_volleys: 0,
            reload_frames: 0,
            missile_decoy_frames: 0,
            countermeasure_reaction_frames: 0,
            must_reload_at_airfield: false,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, COUNTERMEASURES_BEHAVIOR_FIELDS)
    }
}

impl Default for CountermeasuresBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ThingModuleData for CountermeasuresBehaviorModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl Snapshotable for CountermeasuresBehaviorModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

/// Internal state for countermeasures
#[derive(Debug)]
struct CountermeasuresState {
    countermeasures: VecDeque<ObjectId>,
    available_countermeasures: u32,
    active_countermeasures: u32,
    diverted_missiles: u32,
    incoming_missiles: u32,
    reaction_frame: u32,
    next_volley_frame: u32,
    reload_frame: u32,
}

impl Default for CountermeasuresState {
    fn default() -> Self {
        Self {
            countermeasures: VecDeque::new(),
            available_countermeasures: 0,
            active_countermeasures: 0,
            diverted_missiles: 0,
            incoming_missiles: 0,
            reaction_frame: 0,
            next_volley_frame: 0,
            reload_frame: 0,
        }
    }
}

/// Countermeasures behavior. Flare runtime state is owned here, matching the C++ members.
#[derive(Debug)]
pub struct CountermeasuresBehavior {
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    object_id: ObjectID,
    state: CountermeasuresState,
    next_call_frame_and_phase: UnsignedInt,
    upgrade_mux: UpgradeMux,
}

impl CountermeasuresBehavior {
    fn construct_with_object_id(
        object_id: ObjectID,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
        _initial_object: Option<Arc<RwLock<GameObject>>>,
    ) -> Self {
        let mut state = CountermeasuresState::default();
        let guard = module_data.read();
        let data = guard.downcast_ref::<CountermeasuresBehaviorModuleData>().expect("Invalid module data");
        state.available_countermeasures = data.number_of_volleys.saturating_mul(data.volley_size) as u32;
        drop(guard);
        let upgrade_mux = UpgradeMux::new_shared(
            game_engine::common::thing::module::ModuleDataView::new(module_data.clone(), |data| {
                &data.downcast_ref::<CountermeasuresBehaviorModuleData>().expect("Invalid module data").upgrade_mux_data
            }),
        );

        Self {
            module_data,
            object_id,
            state,
            next_call_frame_and_phase: crate::helpers::TheGameLogic::get_frame().saturating_add(1),
            upgrade_mux,
        }
    }

    pub fn new(object_id: ObjectID, module_data: game_engine::common::thing::module::ModuleDataHandle) -> Self {
        Self::construct_with_object_id(object_id, module_data, None)
    }

    pub fn new_from_object_handle(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let object_id = object
            .read()
            .map(|guard| guard.get_id())
            .unwrap_or(OBJECT_INVALID_ID);
        Self::construct_with_object_id(object_id, module_data, Some(object))
    }

    pub fn from_module_thing(
        thing: Arc<dyn ModuleThing>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let module_object = thing
            .as_object()
            .ok_or_else(|| "CountermeasuresBehavior requires an owning object".to_string())?;

        let object_id = module_object.get_object_id();

        Ok(Self::new(object_id, module_data))
    }

    pub fn update(&mut self, current_frame: u32) -> BehaviorResult<UpdateSleepTime> {
        let object = self
            .get_object()
            .map_err(|_| BehaviorError::ModuleDisabled)?;
        let obj_guard = object.read().map_err(|_| BehaviorError::ModuleDisabled)?;
        if obj_guard.is_effectively_dead() {
            return Ok(UpdateSleepTime::Forever);
        }
        if !self.upgrade_mux.is_already_upgraded() {
            return Ok(UpdateSleepTime::Forever);
        }
        let is_airborne = obj_guard.is_airborne_target();
        drop(obj_guard);

        Self::cleanup_expired_countermeasures(&mut self.state)?;

        if is_airborne && self.state.available_countermeasures > 0 {
            let frames_between_volleys = self.module_data.read().downcast_ref::<CountermeasuresBehaviorModuleData>().expect("Invalid module data").frames_between_volleys;
            if self.state.reaction_frame > 0 && self.state.reaction_frame == current_frame {
                self.launch_volley(current_frame)?;
                self.state.next_volley_frame = current_frame + frames_between_volleys;
                self.state.reaction_frame = 0;
            }

            if self.state.next_volley_frame > 0 && self.state.next_volley_frame == current_frame {
                self.launch_volley(current_frame)?;
                self.state.next_volley_frame = current_frame + frames_between_volleys;
            }
        }

        let guard = self.module_data.read();
        let data = guard.downcast_ref::<CountermeasuresBehaviorModuleData>().expect("Invalid module data");
        if self.state.available_countermeasures == 0 && data.reload_frames > 0 {
            if self.state.reload_frame == 0 {
                self.state.reload_frame = current_frame + data.reload_frames;
            } else if self.state.reload_frame <= current_frame {
                Self::reload_countermeasures_internal(data, &mut self.state)?;
            }
        }

        Ok(UpdateSleepTime::None)
    }

    fn launch_volley(&mut self, _current_frame: u32) -> BehaviorResult<()> {
        let (volley_size, volley_arc_angle) = {
            let guard = self.module_data.read();
            let data = guard.downcast_ref::<CountermeasuresBehaviorModuleData>().expect("Invalid module data");
            (data.volley_size, data.volley_arc_angle)
        };
        if volley_size == 0 {
            return Ok(());
        }

        for i in 0..volley_size {
            let ratio = if volley_size > 1 {
                (i as f32) / ((volley_size - 1) as f32) * 2.0 - 1.0
            } else {
                0.0
            };
            let angle = ratio * volley_arc_angle;
            if let Some(countermeasure_id) = self.create_countermeasure(angle)? {
                self.state.countermeasures.push_back(countermeasure_id);
                self.state.active_countermeasures += 1;
                self.state.available_countermeasures =
                    self.state.available_countermeasures.saturating_sub(1);
            }
        }

        Ok(())
    }

    fn create_countermeasure(&self, angle: f32) -> BehaviorResult<Option<ObjectId>> {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<CountermeasuresBehaviorModuleData>().expect("Invalid module data");
        let template_name = data.flare_template_name.as_str();
        if template_name.is_empty() {
            return Ok(None);
        }

        let Some(template) = TheThingFactory::find_template(template_name) else {
            return Ok(None);
        };
        let velocity_factor = data.volley_velocity_factor;
        drop(guard);

        let (spawn_pos, owner_angle, team_arc, unit_dir, owner_velocity) =
            self.with_object(|obj_guard| {
                let pos = *obj_guard.get_position();
                let angle_base = obj_guard.get_orientation();
                let team = obj_guard
                    .with_controlling_player(|player| player.get_default_team())
                    .flatten()
                    .or_else(|| obj_guard.get_team());
                let unit_dir = obj_guard.get_unit_direction_vector_2d();
                let velocity = obj_guard
                    .get_physics()
                    .and_then(|physics| physics.access().ok().map(|phys| phys.get_velocity()))
                    .unwrap_or_else(|| Vec3D::new(0.0, 0.0, 0.0));
                (pos, angle_base, team, unit_dir, velocity)
            })?;

        let Some(team_arc) = team_arc else {
            return Ok(None);
        };

        let team_guard = team_arc.read().map_err(|_| BehaviorError::ModuleDisabled)?;
        let factory = TheThingFactory::get().map_err(|_| BehaviorError::ModuleDisabled)?;
        let flare = factory
            .new_object(template, &*team_guard)
            .map_err(|_| BehaviorError::ModuleDisabled)?;

        let (dir_x, dir_y) = unit_dir;
        let (sin_angle, cos_angle) = angle.sin_cos();
        let rotated_x = dir_x * cos_angle - dir_y * sin_angle;
        let rotated_y = dir_x * sin_angle + dir_y * cos_angle;

        let mut velocity = owner_velocity.length();
        if velocity < 1.0 {
            velocity = -10.0;
        }
        let mut motive = Vec3D::new(rotated_x, rotated_y, 0.0);
        motive *= velocity * velocity_factor;

        {
            let mut flare_guard = flare.write().map_err(|_| BehaviorError::ModuleDisabled)?;
            let _ = flare_guard.set_position(&spawn_pos);
            let _ = flare_guard.set_orientation(owner_angle);
            if let Some(flare_physics) = flare_guard.get_physics() {
                if let Ok(mut physics_guard) = flare_physics.access() {
                    physics_guard.set_velocity(&owner_velocity);
                    physics_guard.apply_motive_force(&motive);
                }
            }
        }

        let id = flare
            .read()
            .map_err(|_| BehaviorError::ModuleDisabled)?
            .get_id();
        Ok(Some(id))
    }

    fn cleanup_expired_countermeasures(state: &mut CountermeasuresState) -> BehaviorResult<()> {
        let mut to_remove = Vec::new();
        for (index, &countermeasure_id) in state.countermeasures.iter().enumerate() {
            if !Self::object_is_valid(countermeasure_id) {
                to_remove.push(index);
            }
        }

        for &index in to_remove.iter().rev() {
            state.countermeasures.remove(index);
            state.active_countermeasures = state.active_countermeasures.saturating_sub(1);
        }

        Ok(())
    }

    fn object_is_valid(object_id: ObjectId) -> bool {
        // Wave 328: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        object_id != OBJECT_INVALID_ID && OBJECT_REGISTRY.with_object(object_id, |_| ()).is_some()
    }

    fn reload_countermeasures_internal(
        module_data: &CountermeasuresBehaviorModuleData,
        state: &mut CountermeasuresState,
    ) -> BehaviorResult<()> {
        state.available_countermeasures = module_data
            .number_of_volleys
            .saturating_mul(module_data.volley_size)
            as u32;
        state.reload_frame = 0;
        Ok(())
    }

    fn random_value(&self) -> f32 {
        get_game_logic_random_value_real(0.0, 1.0)
    }

    fn calculate_distance_squared(&self, obj1_id: ObjectId, obj2_id: ObjectId) -> f32 {
        // Wave 328: empty dual-world → far distance.
        if dual_world_registry_unavailable() {
            return 100.0;
        }

        let Some(pos1) = OBJECT_REGISTRY.with_object(obj1_id, |g| *g.get_position()) else {
            return 100.0;
        };
        let Some(pos2) = OBJECT_REGISTRY.with_object(obj2_id, |g| *g.get_position()) else {
            return 100.0;
        };
        // Prefer ID/pos path: squared planar distance between centers.
        let dx = pos1.x - pos2.x;
        let dy = pos1.y - pos2.y;
        dx * dx + dy * dy
    }

    #[allow(dead_code)]
    fn get_statistics(&self) -> CountermeasuresStatistics {
        CountermeasuresStatistics {
            available_countermeasures: self.state.available_countermeasures,
            active_countermeasures: self.state.active_countermeasures,
            diverted_missiles: self.state.diverted_missiles,
            incoming_missiles: self.state.incoming_missiles,
        }
    }

    fn owner_object_id(&self) -> ObjectID {
        self.object_id
    }

    fn with_object<R>(&self, f: impl FnOnce(&GameObject) -> R) -> BehaviorResult<R> {
        let id = self.owner_object_id();
        if id == OBJECT_INVALID_ID {
            return Err(BehaviorError::ObjectNotFound { id });
        }
        OBJECT_REGISTRY
            .with_object(id, f)
            .ok_or(BehaviorError::ObjectNotFound { id })
    }

    fn get_object(&self) -> BehaviorResult<Arc<RwLock<GameObject>>> {
        // Wave 328: empty dual-world → ObjectNotFound.
        if dual_world_registry_unavailable() {
            return Err(BehaviorError::ObjectNotFound {
                id: self.owner_object_id(),
            });
        }

        let id = self.owner_object_id();
        if id == OBJECT_INVALID_ID {
            return Err(BehaviorError::ObjectNotFound { id });
        }
        OBJECT_REGISTRY
            .get_object(id)
            .ok_or(BehaviorError::ObjectNotFound { id })
    }

    fn get_current_frame(&self) -> UnsignedInt {
        TheGameLogic::get_frame()
    }

    pub fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.upgrade_mux.crc(xfer).map_err(|err| {
            Box::new(std::io::Error::new(std::io::ErrorKind::Other, err))
                as Box<dyn std::error::Error + Send + Sync>
        })?;
        Ok(())
    }

    pub fn xfer(
        &mut self,
        xfer: &mut dyn Xfer,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let current_version: XferVersion = 2;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)?;
        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase).map_err(
            |err| {
                Box::new(std::io::Error::new(std::io::ErrorKind::Other, err))
                    as Box<dyn std::error::Error + Send + Sync>
            },
        )?;
        self.upgrade_mux.xfer(xfer).map_err(|err| {
            Box::new(std::io::Error::new(std::io::ErrorKind::Other, err))
                as Box<dyn std::error::Error + Send + Sync>
        })?;

        if current_version >= 2 {
            let state = &mut self.state;
            let mut count: UnsignedInt = state.countermeasures.len() as UnsignedInt;
            xfer.xfer_unsigned_int(&mut count)?;
            if xfer.is_loading() {
                state.countermeasures.clear();
            }
            if xfer.is_loading() {
                for _ in 0..count {
                    let mut id: UnsignedInt = 0;
                    xfer.xfer_unsigned_int(&mut id)?;
                    state.countermeasures.push_back(id);
                }
            } else {
                for id in state.countermeasures.iter() {
                    let mut tmp = *id;
                    xfer.xfer_unsigned_int(&mut tmp)?;
                }
            }

            xfer.xfer_unsigned_int(&mut state.available_countermeasures)?;
            xfer.xfer_unsigned_int(&mut state.active_countermeasures)?;
            xfer.xfer_unsigned_int(&mut state.diverted_missiles)?;
            xfer.xfer_unsigned_int(&mut state.incoming_missiles)?;
            xfer.xfer_unsigned_int(&mut state.reaction_frame)?;
            xfer.xfer_unsigned_int(&mut state.next_volley_frame)?;
        }
        Ok(())
    }

    pub fn load_post_process(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.upgrade_mux.load_post_process().map_err(|err| {
            Box::new(std::io::Error::new(std::io::ErrorKind::Other, err))
                as Box<dyn std::error::Error + Send + Sync>
        })?;
        Ok(())
    }
}

impl CountermeasuresBehaviorInterface for CountermeasuresBehavior {
    fn report_missile_for_countermeasures(
        &mut self,
        missile_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 328: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        if missile_id == OBJECT_INVALID_ID {
            return Ok(());
        }
        self.state.incoming_missiles += 1;

        let has_countermeasures =
            self.state.available_countermeasures + self.state.active_countermeasures > 0;
        let (evasion_rate, reaction_frames, decoy_frames) = {
            let guard = self.module_data.read();
            let data = guard.downcast_ref::<CountermeasuresBehaviorModuleData>().expect("Invalid module data");
            (data.evasion_rate, data.countermeasure_reaction_frames, data.missile_decoy_frames)
        };
        if has_countermeasures && self.random_value() < evasion_rate {
            debug_assert!(
                reaction_frames < decoy_frames,
                "MissileDecoyDelay must be larger than ReactionLaunchLatency"
            );

            let Some(missile_arc) = TheGameLogic::find_object_by_id(missile_id) else {
                return Ok(());
            };
            let Ok(missile_guard) = missile_arc.read() else {
                return Ok(());
            };

            let current_frame = self.get_current_frame();
            let modules = missile_guard.get_behavior_modules();

            let mut diverted = false;
            for mut behavior in modules {
                let Ok(mut behavior) = behavior.access() else {
                    continue;
                };
                if let Some(projectile) = behavior.get_projectile_update_interface() {
                    projectile.set_frames_till_countermeasure_diversion_occurs(
                        decoy_frames,
                        current_frame,
                    );
                    diverted = true;
                    break;
                }
            }

            if diverted {
                self.state.diverted_missiles += 1;

                if self.state.active_countermeasures == 0 && self.state.reaction_frame == 0 {
                    self.state.reaction_frame = current_frame + reaction_frames;
                }
            }
        }

        Ok(())
    }

    fn calculate_countermeasure_to_divert_to(
        &self,
        _victim_id: ObjectID,
    ) -> Result<ObjectID, Box<dyn std::error::Error + Send + Sync>> {
        let max_check = std::cmp::max(self.module_data.read().downcast_ref::<CountermeasuresBehaviorModuleData>().expect("Invalid module data").volley_size as usize, 1);
        for &countermeasure_id in self.state.countermeasures.iter().rev().take(max_check) {
            if Self::object_is_valid(countermeasure_id) {
                return Ok(countermeasure_id);
            }
        }
        Ok(INVALID_OBJECT_ID)
    }

    fn reload_countermeasures(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<CountermeasuresBehaviorModuleData>().expect("Invalid module data");
        Self::reload_countermeasures_internal(data, &mut self.state)
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
    }

    fn is_active(&self) -> bool {
        self.upgrade_mux.is_already_upgraded()
    }
}

impl UpdateModuleInterface for CountermeasuresBehavior {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        let current_frame = self.get_current_frame();
        self.update(current_frame)
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
    }

    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        DisabledMaskType::HELD
    }
}

impl UpgradeModuleInterface for CountermeasuresBehavior {
    fn can_upgrade(&mut self, upgrade_mask: crate::common::UpgradeMaskType) -> bool {
        let mask = UpgradeMask::from_bits_retain(upgrade_mask.bits());
        self.upgrade_mux.test_upgrade_conditions(mask)
    }

    fn apply_upgrade(&mut self, upgrade_mask: crate::common::UpgradeMaskType) -> bool {
        // Wave 328: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        let mask = UpgradeMask::from_bits_retain(upgrade_mask.bits());
        let object_id = self.object_id;
        OBJECT_REGISTRY
            .with_object_mut(object_id, |object_guard| {
                if self.upgrade_mux.attempt_upgrade(mask, object_guard) {
                    let now = crate::helpers::TheGameLogic::get_frame();
                    self.next_call_frame_and_phase = now.saturating_add(1);
                    object_guard.reschedule_installed_update(&self.module_data, self.next_call_frame_and_phase);
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false)
    }

    fn remove_upgrade(&mut self, upgrade_mask: crate::common::UpgradeMaskType) {
        let mask = UpgradeMask::from_bits_retain(upgrade_mask.bits());
        let _ = self.upgrade_mux.reset_upgrade(mask);
    }
}

impl BehaviorModuleInterface for CountermeasuresBehavior {
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_upgrade(&mut self) -> Option<&mut dyn UpgradeModuleInterface> {
        Some(self)
    }

    fn get_countermeasures_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn CountermeasuresBehaviorInterface> {
        Some(self)
    }

    fn get_countermeasures_behavior_interface_const(
        &self,
    ) -> Option<&dyn CountermeasuresBehaviorInterface> {
        Some(self)
    }
}

/// Glue object that exposes CountermeasuresBehavior through the shared Module trait.
pub struct CountermeasuresBehaviorModule {
    behavior: CountermeasuresBehavior,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl CountermeasuresBehaviorModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.next_call_frame_and_phase
    }

    pub fn new(
        behavior: CountermeasuresBehavior,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior(&self) -> &CountermeasuresBehavior {
        &self.behavior
    }

    pub fn behavior_mut(&mut self) -> &mut CountermeasuresBehavior {
        &mut self.behavior
    }
}

impl Snapshotable for CountermeasuresBehaviorModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.crc(xfer).map_err(|err| err.to_string())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.xfer(xfer).map_err(|err| err.to_string())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.behavior
            .load_post_process()
            .map_err(|err| err.to_string())
    }
}

impl EngineModule for CountermeasuresBehaviorModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }

    fn on_object_created(&mut self) {}

    fn on_delete(&mut self) {}

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// C++ `UpdateModule` initial wake frame, reached through the typed
    /// `Module::get_initial_wake_frame()` accessor instead of the former
    /// `as_any().downcast_ref::<Self>()` chain in `initial_update_wake_frame`.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.initial_wake_frame())
    }
}

/// Statistics for countermeasures behavior
#[derive(Debug, Clone)]
pub struct CountermeasuresStatistics {
    pub available_countermeasures: u32,
    pub active_countermeasures: u32,
    pub diverted_missiles: u32,
    pub incoming_missiles: u32,
}

/// Factory for creating CountermeasuresBehavior instances
pub struct CountermeasuresBehaviorFactory;

impl CountermeasuresBehaviorFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<
        Box<dyn crate::modules::BehaviorModuleInterface>,
        Box<dyn std::error::Error + Send + Sync>,
    > {
        if !module_data.is::<CountermeasuresBehaviorModuleData>() {
            return Err("Invalid module data type for CountermeasuresBehavior".into());
        }
        let behavior = CountermeasuresBehavior::new_from_object_handle(thing, module_data);
        Ok(Box::new(behavior))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::system::xfer_load::XferLoad;
    use game_engine::common::system::xfer_save::XferSave;
    use std::io::Cursor;

    fn create_test_behavior() -> CountermeasuresBehavior {
        let mut data = CountermeasuresBehaviorModuleData::default();
        data.number_of_volleys = 3;
        data.volley_size = 4;
        data.frames_between_volleys = 5;
        data.reload_frames = 30;
        data.countermeasure_reaction_frames = 3;
        data.evasion_rate = 0.5;
        let data_arc = game_engine::common::thing::module::ModuleDataHandle::new(data);
        CountermeasuresBehavior::new(1, data_arc)
    }

    #[test]
    fn countermeasures_parses_mux_and_leaf_fields_in_one_body_and_keeps_end_boundary() {
        let mut data = CountermeasuresBehaviorModuleData::default();
        INI::new()
            .with_inline_source(
                "VolleySize = 3\n\
             TriggeredBy = Upgrade_A Upgrade_B\n\
             NumberOfVolleys = 5\n\
             ConflictsWith = Upgrade_Conflict\n\
             RemovesUpgrades = Upgrade_Remove\n\
             RequiresAllTriggers = Yes\n\
             FXListUpgrade = FX_Upgrade\n\
             End\n",
                |ini| data.parse_from_ini(ini),
            )
            .expect("one mixed C++ module body");
        assert_eq!(data.volley_size, 3);
        assert_eq!(data.number_of_volleys, 5);
        assert_eq!(
            data.upgrade_mux_data.definition
                .activation_upgrade_names
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>(),
            ["Upgrade_A", "Upgrade_B"]
        );
        assert_eq!(
            data.upgrade_mux_data.definition.conflicting_upgrade_names[0].as_str(),
            "Upgrade_Conflict"
        );
        assert_eq!(
            data.upgrade_mux_data.definition.removal_upgrade_names[0].as_str(),
            "Upgrade_Remove"
        );
        assert!(data.upgrade_mux_data.definition.requires_all_triggers);
        assert_eq!(
            data.upgrade_mux_data.definition
                .fx_list_name
                .as_ref()
                .map(|name| name.as_str()),
            Some("FX_Upgrade")
        );
        // The old second parser also rejected a valid empty body after End.
        INI::new()
            .with_inline_source("End\n", |ini| data.parse_from_ini(ini))
            .expect("End completes this single module body");
        let error = INI::new()
            .with_inline_source("RequiresAllTriggers = nonsense\nEnd\n", |ini| {
                data.parse_from_ini(ini)
            })
            .expect_err("inherited fields retain their strict value parser");
        assert_eq!(error, INIError::InvalidData);
    }

    #[test]
    fn behavior_initializes_available_countermeasures() {
        let behavior = create_test_behavior();
        let stats = behavior.get_statistics();
        assert_eq!(stats.available_countermeasures, 12);
    }

    #[test]
    fn reload_sets_available_countermeasures() {
        let mut behavior = create_test_behavior();
        behavior.state.available_countermeasures = 0;
        behavior.reload_countermeasures().unwrap();
        assert_eq!(behavior.get_statistics().available_countermeasures, 12);
    }

    #[test]
    fn random_value_is_between_zero_and_one() {
        let behavior = create_test_behavior();
        let value = behavior.random_value();
        assert!(value >= 0.0 && value <= 1.0);
    }

    #[test]
    fn parse_duration_frames_accepts_duration_suffixes() {
        assert_eq!(parse_duration_frames("1500ms").expect("duration"), 45);
        assert_eq!(parse_duration_frames("1.5s").expect("duration"), 45);
    }

    #[test]
    fn xfer_preserves_cpp_countermeasure_runtime_fields_only() {
        let mut saved = create_test_behavior();
        saved.next_call_frame_and_phase = 0x6721;
        saved.state.countermeasures.push_back(10);
        saved.state.countermeasures.push_back(20);
        saved.state.available_countermeasures = 7;
        saved.state.active_countermeasures = 2;
        saved.state.diverted_missiles = 3;
        saved.state.incoming_missiles = 4;
        saved.state.reaction_frame = 100;
        saved.state.next_volley_frame = 125;
        saved.state.reload_frame = 900;

        let mut bytes = Cursor::new(Vec::new());
        {
            let mut xfer = XferSave::new(&mut bytes, 1);
            saved.xfer(&mut xfer).unwrap();
        }

        bytes.set_position(0);
        let mut loaded = create_test_behavior();
        loaded.next_call_frame_and_phase = 0;
        loaded.state.reload_frame = 55;
        {
            let mut xfer = XferLoad::new(&mut bytes, 1);
            loaded.xfer(&mut xfer).unwrap();
        }

        assert_eq!(loaded.next_call_frame_and_phase, 0x6721);
        let state = &loaded.state;
        assert_eq!(
            state.countermeasures.iter().copied().collect::<Vec<_>>(),
            vec![10, 20]
        );
        assert_eq!(state.available_countermeasures, 7);
        assert_eq!(state.active_countermeasures, 2);
        assert_eq!(state.diverted_missiles, 3);
        assert_eq!(state.incoming_missiles, 4);
        assert_eq!(state.reaction_frame, 100);
        assert_eq!(state.next_volley_frame, 125);
        assert_eq!(state.reload_frame, 55);
    }
}
