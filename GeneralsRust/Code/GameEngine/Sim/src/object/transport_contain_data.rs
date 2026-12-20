//! Authored module data and INI field tables for `TransportContain` and its
//! five derived containers (`HelixContain`, `InternetHackContain`,
//! `OverlordContain`, `RailedTransportContain`, `RiderChangeContain`).
//!
//! Moved from `GameLogic/src/object/contain/{transport,helix,internet_hack,
//! overlord,railed_transport,rider_change}_contain.rs`. `ContainerIniParse`
//! adapters remain in `GameLogic`.

use std::any::Any;

use crate::kind_of::classic::KindOf;
use crate::object::ObjectStatusMaskType;
use crate::object::open_contain::{OPEN_CONTAIN_FIELDS, OpenContainModuleData};
use crate::weapon::WeaponSetType;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::model_condition::ModelConditionFlags;
use game_engine::common::thing::ai_update_data::LocomotorSetType;
use game_engine::common::thing::module::{ModuleData, NameKeyType};

fn parse_with_fields_allow_unknown<T>(
    config: &str,
    data: &mut T,
    fields: &[FieldParse<T>],
) -> Result<(), INIError> {
    let mut ini = INI::new();
    ini.with_inline_source(config, |ini| {
        ini.init_from_ini_with_fields_allow_unknown(data, fields)
    })?;
    Ok(())
}

/// Initial payload configuration.
#[derive(Debug, Clone)]
pub struct InitialPayload {
    pub name: String,
    pub count: i32,
}

impl Default for InitialPayload {
    fn default() -> Self {
        Self {
            name: String::new(),
            count: 0,
        }
    }
}

/// Configuration data for `TransportContain` module.
#[derive(Debug, Clone)]
pub struct TransportContainModuleData {
    /// Configuration from parent `OpenContain`.
    pub base: OpenContainModuleData,
    /// Maximum units that can be inside (slot-based).
    pub slot_capacity: i32,
    /// Exit pitch rate.
    pub exit_pitch_rate: f32,
    /// Exit bone name.
    pub exit_bone: String,
    /// Initial payload configuration.
    pub initial_payload: InitialPayload,
    /// Health regeneration rate.
    pub health_regen: f32,
    /// Exit delay in frames.
    pub exit_delay: u32,
    /// Scatter nearby units on exit.
    pub scatter_nearby_on_exit: bool,
    /// Orient like container on exit.
    pub orient_like_container_on_exit: bool,
    /// Keep container velocity on exit.
    pub keep_container_velocity_on_exit: bool,
    /// Go aggressive on exit.
    pub go_aggressive_on_exit: bool,
    /// Armed riders upgrade weapon set.
    pub armed_riders_upgrade_weapon_set: bool,
    /// Reset mood check time on exit.
    pub reset_mood_check_time_on_exit: bool,
    /// Destroy riders who are not free to exit.
    pub destroy_riders_who_are_not_free_to_exit: bool,
    /// Delay exit when in air.
    pub is_delay_exit_in_air: bool,
}

impl Default for TransportContainModuleData {
    fn default() -> Self {
        let mut base = OpenContainModuleData::default();
        base.allow_inside_kind_of = KindOf::Infantry.cpp_mask();

        Self {
            base,
            slot_capacity: 0,
            exit_pitch_rate: 0.0,
            exit_bone: String::new(),
            initial_payload: Default::default(),
            health_regen: 0.0,
            exit_delay: 0,
            scatter_nearby_on_exit: true,
            orient_like_container_on_exit: false,
            keep_container_velocity_on_exit: false,
            go_aggressive_on_exit: false,
            armed_riders_upgrade_weapon_set: false,
            reset_mood_check_time_on_exit: true,
            destroy_riders_who_are_not_free_to_exit: false,
            is_delay_exit_in_air: false,
        }
    }
}

impl ModuleData for TransportContainModuleData {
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

impl TransportContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            TRANSPORT_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, TRANSPORT_CONTAIN_FIELDS)
    }
}

fn parse_slot_capacity(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.slot_capacity = INI::parse_int(token)?;
    Ok(())
}

fn parse_scatter_nearby_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.scatter_nearby_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_orient_like_container_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.orient_like_container_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_keep_container_velocity_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.keep_container_velocity_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_go_aggressive_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.go_aggressive_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_reset_mood_check_time_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.reset_mood_check_time_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_destroy_riders_who_are_not_free_to_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.destroy_riders_who_are_not_free_to_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_exit_bone(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.exit_bone = INI::parse_ascii_string(token)?;
    Ok(())
}

fn parse_exit_pitch_rate(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.exit_pitch_rate = INI::parse_angular_velocity_real(token)?;
    Ok(())
}

fn parse_initial_payload(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = tokens.first().ok_or(INIError::InvalidData)?;
    let count = match tokens.get(1) {
        Some(token) => INI::parse_int(token)?,
        None => 1,
    };
    data.initial_payload.name = name.to_string();
    data.initial_payload.count = count;
    Ok(())
}

fn parse_health_regen_percent_per_sec(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.health_regen = INI::parse_real(token)?;
    Ok(())
}

fn parse_exit_delay(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.exit_delay = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_armed_riders_upgrade_weapon_set(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.armed_riders_upgrade_weapon_set = INI::parse_bool(token)?;
    Ok(())
}

fn parse_delay_exit_in_air(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.is_delay_exit_in_air = INI::parse_bool(token)?;
    Ok(())
}

pub const TRANSPORT_CONTAIN_FIELDS: &[FieldParse<TransportContainModuleData>] = &[
    FieldParse {
        token: "Slots",
        parse: parse_slot_capacity,
    },
    FieldParse {
        token: "ScatterNearbyOnExit",
        parse: parse_scatter_nearby_on_exit,
    },
    FieldParse {
        token: "OrientLikeContainerOnExit",
        parse: parse_orient_like_container_on_exit,
    },
    FieldParse {
        token: "KeepContainerVelocityOnExit",
        parse: parse_keep_container_velocity_on_exit,
    },
    FieldParse {
        token: "GoAggressiveOnExit",
        parse: parse_go_aggressive_on_exit,
    },
    FieldParse {
        token: "ResetMoodCheckTimeOnExit",
        parse: parse_reset_mood_check_time_on_exit,
    },
    FieldParse {
        token: "DestroyRidersWhoAreNotFreeToExit",
        parse: parse_destroy_riders_who_are_not_free_to_exit,
    },
    FieldParse {
        token: "ExitBone",
        parse: parse_exit_bone,
    },
    FieldParse {
        token: "ExitPitchRate",
        parse: parse_exit_pitch_rate,
    },
    FieldParse {
        token: "InitialPayload",
        parse: parse_initial_payload,
    },
    FieldParse {
        token: "HealthRegen%PerSec",
        parse: parse_health_regen_percent_per_sec,
    },
    FieldParse {
        token: "ExitDelay",
        parse: parse_exit_delay,
    },
    FieldParse {
        token: "ArmedRidersUpgradeMyWeaponSet",
        parse: parse_armed_riders_upgrade_weapon_set,
    },
    FieldParse {
        token: "DelayExitInAir",
        parse: parse_delay_exit_in_air,
    },
];

/// Configuration data for `HelixContain` module.
#[derive(Debug, Clone)]
pub struct HelixContainModuleData {
    /// Configuration from parent `TransportContain`.
    pub base: TransportContainModuleData,
    /// List of payload template names.
    pub payload_template_name_data: Vec<String>,
    /// Whether to draw pips for contained units.
    pub draw_pips: bool,
}

impl Default for HelixContainModuleData {
    fn default() -> Self {
        Self {
            base: Default::default(),
            payload_template_name_data: Vec::new(),
            draw_pips: true,
        }
    }
}

impl ModuleData for HelixContainModuleData {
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

impl HelixContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_ancestor_fields(
            self,
            |data| &mut data.base,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            TRANSPORT_CONTAIN_FIELDS,
            HELIX_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, HELIX_CONTAIN_FIELDS)
    }
}

fn parse_helix_payload_template_name(
    _ini: &mut INI,
    data: &mut HelixContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.payload_template_name_data
        .extend(tokens.iter().map(|token| (*token).to_string()));
    Ok(())
}

fn parse_should_draw_pips(
    _ini: &mut INI,
    data: &mut HelixContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.draw_pips = INI::parse_bool(token)?;
    Ok(())
}

const HELIX_CONTAIN_FIELDS: &[FieldParse<HelixContainModuleData>] = &[
    FieldParse {
        token: "PayloadTemplateName",
        parse: parse_helix_payload_template_name,
    },
    FieldParse {
        token: "ShouldDrawPips",
        parse: parse_should_draw_pips,
    },
];

/// Configuration data for `InternetHackContain` module.
#[derive(Debug, Clone, Default)]
pub struct InternetHackContainModuleData {
    /// Configuration from parent `TransportContain`.
    pub base: TransportContainModuleData,
    // Hack-specific parameters would go here
}

impl ModuleData for InternetHackContainModuleData {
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

impl InternetHackContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.base.parse_from_ini(ini)
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)
    }
}

/// Configuration data for `OverlordContain` module.
/// Matches C++ `OverlordContainModuleData` (`OverlordContain.h:20-33`).
#[derive(Debug, Clone)]
pub struct OverlordContainModuleData {
    /// Configuration from parent `TransportContain`.
    pub base: TransportContainModuleData,
    /// List of payload template names that can be loaded.
    pub payload_template_names: Vec<String>,
    /// Whether the rider sinks experience from the Overlord.
    pub experience_sink_for_rider: bool,
}

impl Default for OverlordContainModuleData {
    fn default() -> Self {
        Self {
            base: Default::default(),
            payload_template_names: Vec::new(),
            experience_sink_for_rider: true, // Matches C++ default
        }
    }
}

impl ModuleData for OverlordContainModuleData {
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

impl OverlordContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_ancestor_fields(
            self,
            |data| &mut data.base,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            TRANSPORT_CONTAIN_FIELDS,
            OVERLORD_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, OVERLORD_CONTAIN_FIELDS)
    }
}

fn parse_overlord_payload_template_name(
    _ini: &mut INI,
    data: &mut OverlordContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.payload_template_names
        .extend(tokens.iter().map(|token| (*token).to_string()));
    Ok(())
}

fn parse_experience_sink_for_rider(
    _ini: &mut INI,
    data: &mut OverlordContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.experience_sink_for_rider = INI::parse_bool(token)?;
    Ok(())
}

const OVERLORD_CONTAIN_FIELDS: &[FieldParse<OverlordContainModuleData>] = &[
    FieldParse {
        token: "PayloadTemplateName",
        parse: parse_overlord_payload_template_name,
    },
    FieldParse {
        token: "ExperienceSinkForRider",
        parse: parse_experience_sink_for_rider,
    },
];

/// Configuration data for `RailedTransportContain` module.
#[derive(Debug, Clone, Default)]
pub struct RailedTransportContainModuleData {
    /// Configuration from parent `TransportContain`.
    pub base: TransportContainModuleData,
}

impl ModuleData for RailedTransportContainModuleData {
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

impl RailedTransportContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.base.parse_from_ini(ini)
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)
    }
}

/// Configuration data for `RiderChangeContain` module.
#[derive(Debug, Clone)]
pub struct RiderChangeContainModuleData {
    /// Configuration from parent `TransportContain`.
    pub base: TransportContainModuleData,
    /// Rider info entries.
    pub riders: [RiderInfo; 8],
    /// Scuttle delay in frames.
    pub scuttle_frames: u32,
    /// Scuttle status (model condition).
    pub scuttle_state: ModelConditionFlags,
}

/// Authored rider slot entry for `RiderChangeContain`.
#[derive(Debug, Clone)]
pub struct RiderInfo {
    pub template_name: String,
    pub model_condition_flag: ModelConditionFlags,
    pub weapon_set_flag: WeaponSetType,
    pub object_status: ObjectStatusMaskType,
    pub command_set: AsciiString,
    pub locomotor_set: LocomotorSetType,
}

impl Default for RiderInfo {
    fn default() -> Self {
        Self {
            template_name: String::new(),
            model_condition_flag: ModelConditionFlags::empty(),
            weapon_set_flag: WeaponSetType::Veteran,
            object_status: ObjectStatusMaskType::empty(),
            command_set: AsciiString::new(),
            locomotor_set: LocomotorSetType::Invalid,
        }
    }
}

impl Default for RiderChangeContainModuleData {
    fn default() -> Self {
        Self {
            base: Default::default(),
            riders: std::array::from_fn(|_| RiderInfo::default()),
            scuttle_frames: 0,
            scuttle_state: ModelConditionFlags::TOPPLED,
        }
    }
}

impl ModuleData for RiderChangeContainModuleData {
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

impl RiderChangeContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_ancestor_fields(
            self,
            |data| &mut data.base,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            TRANSPORT_CONTAIN_FIELDS,
            RIDER_CHANGE_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, RIDER_CHANGE_FIELDS)
    }
}

fn parse_rider_info_at(
    index: usize,
    _ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.len() < 6 {
        return Err(INIError::InvalidData);
    }

    data.riders[index] = RiderInfo {
        template_name: tokens[0].to_string(),
        model_condition_flag: parse_model_condition_flag(tokens[1])?,
        weapon_set_flag: parse_weapon_set_type(tokens[2])?,
        object_status: parse_object_status(tokens[3])?,
        command_set: AsciiString::from(tokens[4]),
        locomotor_set: parse_locomotor_set_type(tokens[5])?,
    };
    Ok(())
}

fn parse_rider1(
    ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_rider_info_at(0, ini, data, tokens)
}

fn parse_rider2(
    ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_rider_info_at(1, ini, data, tokens)
}

fn parse_rider3(
    ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_rider_info_at(2, ini, data, tokens)
}

fn parse_rider4(
    ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_rider_info_at(3, ini, data, tokens)
}

fn parse_rider5(
    ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_rider_info_at(4, ini, data, tokens)
}

fn parse_rider6(
    ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_rider_info_at(5, ini, data, tokens)
}

fn parse_rider7(
    ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_rider_info_at(6, ini, data, tokens)
}

fn parse_rider8(
    ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_rider_info_at(7, ini, data, tokens)
}

fn parse_scuttle_delay(
    _ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.scuttle_frames = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_scuttle_status(
    _ini: &mut INI,
    data: &mut RiderChangeContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.scuttle_state = parse_model_condition_flag(token)?;
    Ok(())
}

const RIDER_CHANGE_FIELDS: &[FieldParse<RiderChangeContainModuleData>] = &[
    FieldParse {
        token: "Rider1",
        parse: parse_rider1,
    },
    FieldParse {
        token: "Rider2",
        parse: parse_rider2,
    },
    FieldParse {
        token: "Rider3",
        parse: parse_rider3,
    },
    FieldParse {
        token: "Rider4",
        parse: parse_rider4,
    },
    FieldParse {
        token: "Rider5",
        parse: parse_rider5,
    },
    FieldParse {
        token: "Rider6",
        parse: parse_rider6,
    },
    FieldParse {
        token: "Rider7",
        parse: parse_rider7,
    },
    FieldParse {
        token: "Rider8",
        parse: parse_rider8,
    },
    FieldParse {
        token: "ScuttleDelay",
        parse: parse_scuttle_delay,
    },
    FieldParse {
        token: "ScuttleStatus",
        parse: parse_scuttle_status,
    },
];

fn parse_locomotor_set_type(token: &str) -> Result<LocomotorSetType, INIError> {
    let mut name = token.trim().to_ascii_uppercase();
    if let Some(stripped) = name.strip_prefix("SET_") {
        name = stripped.to_string();
    }

    match name.as_str() {
        "NORMAL" => Ok(LocomotorSetType::Normal),
        "NORMAL_UPGRADED" => Ok(LocomotorSetType::NormalUpgraded),
        "FREEFALL" => Ok(LocomotorSetType::Freefall),
        "WANDER" => Ok(LocomotorSetType::Wander),
        "PANIC" => Ok(LocomotorSetType::Panic),
        "TAXIING" => Ok(LocomotorSetType::Taxiing),
        "SUPERSONIC" => Ok(LocomotorSetType::Supersonic),
        "SLUGGISH" => Ok(LocomotorSetType::Sluggish),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_weapon_set_type(token: &str) -> Result<WeaponSetType, INIError> {
    let mut name = token.trim().to_ascii_uppercase();
    if let Some(stripped) = name.strip_prefix("WEAPONSET_") {
        name = stripped.to_string();
    }

    match name.as_str() {
        "VETERAN" => Ok(WeaponSetType::Veteran),
        "ELITE" => Ok(WeaponSetType::Elite),
        "HERO" => Ok(WeaponSetType::Hero),
        "PLAYER_UPGRADE" => Ok(WeaponSetType::PlayerUpgrade),
        "CRATEUPGRADE_ONE" | "CRATE_UPGRADE_ONE" => Ok(WeaponSetType::CrateUpgradeOne),
        "CRATEUPGRADE_TWO" | "CRATE_UPGRADE_TWO" => Ok(WeaponSetType::CrateUpgradeTwo),
        "VEHICLE_HIJACK" => Ok(WeaponSetType::VehicleHijack),
        "CARBOMB" | "CAR_BOMB" => Ok(WeaponSetType::CarBomb),
        "MINE_CLEARING_DETAIL" => Ok(WeaponSetType::MineClearingDetail),
        "RIDER1" | "WEAPON_RIDER1" => Ok(WeaponSetType::WeaponRider1),
        "RIDER2" | "WEAPON_RIDER2" => Ok(WeaponSetType::WeaponRider2),
        "RIDER3" | "WEAPON_RIDER3" => Ok(WeaponSetType::WeaponRider3),
        "RIDER4" | "WEAPON_RIDER4" => Ok(WeaponSetType::WeaponRider4),
        "RIDER5" | "WEAPON_RIDER5" => Ok(WeaponSetType::WeaponRider5),
        "RIDER6" | "WEAPON_RIDER6" => Ok(WeaponSetType::WeaponRider6),
        "RIDER7" | "WEAPON_RIDER7" => Ok(WeaponSetType::WeaponRider7),
        "RIDER8" | "WEAPON_RIDER8" => Ok(WeaponSetType::WeaponRider8),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_object_status(token: &str) -> Result<ObjectStatusMaskType, INIError> {
    let name = token.trim();
    ObjectStatusMaskType::from_case_insensitive_name(name)
        .or_else(|| {
            name.strip_prefix("OBJECT_STATUS_")
                .and_then(ObjectStatusMaskType::from_case_insensitive_name)
        })
        .ok_or(INIError::InvalidData)
}

fn parse_model_condition_flag(token: &str) -> Result<ModelConditionFlags, INIError> {
    parse_model_condition_name(token).ok_or(INIError::InvalidData)
}

/// Preserves `GameLogic/src/upgrade/modules/model_condition.rs::parse_model_condition_flag`.
fn parse_model_condition_name(value: &str) -> Option<ModelConditionFlags> {
    let key = value.trim();
    if key.is_empty() {
        return None;
    }
    let mut upper = key.to_uppercase();
    if let Some(stripped) = upper.strip_prefix("MODELCONDITION_") {
        upper = stripped.to_string();
    }
    if let Some(flag) = ModelConditionFlags::from_ini_name(&upper) {
        return Some(flag);
    }
    let normalized = upper.replace('_', "");
    match normalized.as_str() {
        "INVALID" => Some(ModelConditionFlags::Invalid),
        "PRISTINE" => Some(ModelConditionFlags::PRISTINE),
        "DAMAGED" => Some(ModelConditionFlags::DAMAGED),
        "REALLYDAMAGED" => Some(ModelConditionFlags::REALLY_DAMAGED),
        "RUBBLE" => Some(ModelConditionFlags::RUBBLE),
        "MOVING" => Some(ModelConditionFlags::MOVING),
        "FIRINGPRIMARY" => Some(ModelConditionFlags::FIRING_PRIMARY),
        "FIRINGSECONDARY" => Some(ModelConditionFlags::FIRING_SECONDARY),
        "FIRINGTERTIARY" => Some(ModelConditionFlags::FIRING_TERTIARY),
        "SELECTED" => Some(ModelConditionFlags::SELECTED),
        "POWERPLANTUPGRADING" => Some(ModelConditionFlags::POWER_PLANT_UPGRADING),
        "POWERPLANTUPGRADED" => Some(ModelConditionFlags::POWER_PLANT_UPGRADED),
        "ACTIVELYBEINGCONSTRUCTED" => Some(ModelConditionFlags::ACTIVELY_BEING_CONSTRUCTED),
        "PARTIALLYCONSTRUCTED" => Some(ModelConditionFlags::PARTIALLY_CONSTRUCTED),
        "AWAITINGCONSTRUCTION" => Some(ModelConditionFlags::AWAITING_CONSTRUCTION),
        "CONSTRUCTIONCOMPLETE" => Some(ModelConditionFlags::CONSTRUCTION_COMPLETE),
        "NIGHT" => Some(ModelConditionFlags::NIGHT),
        "SNOW" => Some(ModelConditionFlags::SNOW),
        "WEAPONUPGRADED" => Some(ModelConditionFlags::WEAPON_UPGRADED),
        "ARMORUPGRADED" => Some(ModelConditionFlags::ARMOR_UPGRADED),
        "DOOR1OPENING" => Some(ModelConditionFlags::DOOR_1_OPENING),
        "DOOR1WAITINGOPEN" => Some(ModelConditionFlags::DOOR_1_WAITING_OPEN),
        "DOOR1CLOSING" => Some(ModelConditionFlags::DOOR_1_CLOSING),
        "DOOR2OPENING" => Some(ModelConditionFlags::DOOR_2_OPENING),
        "DOOR2WAITINGOPEN" => Some(ModelConditionFlags::DOOR_2_WAITING_OPEN),
        "DOOR2CLOSING" => Some(ModelConditionFlags::DOOR_2_CLOSING),
        "DOOR3OPENING" => Some(ModelConditionFlags::DOOR_3_OPENING),
        "DOOR3WAITINGOPEN" => Some(ModelConditionFlags::DOOR_3_WAITING_OPEN),
        "DOOR3CLOSING" => Some(ModelConditionFlags::DOOR_3_CLOSING),
        "DOOR4OPENING" => Some(ModelConditionFlags::DOOR_4_OPENING),
        "DOOR4WAITINGOPEN" => Some(ModelConditionFlags::DOOR_4_WAITING_OPEN),
        "DOOR4CLOSING" => Some(ModelConditionFlags::DOOR_4_CLOSING),
        "PARACHUTING" => Some(ModelConditionFlags::PARACHUTING),
        "EXPLODEDFLAILING" => Some(ModelConditionFlags::EXPLODED_FLAILING),
        "EXPLODEDBOUNCING" => Some(ModelConditionFlags::EXPLODED_BOUNCING),
        "SPLATTED" => Some(ModelConditionFlags::SPLATTED),
        "CAPTURED" => Some(ModelConditionFlags::CAPTURED),
        "CENTERTORIGHT" => Some(ModelConditionFlags::CenterToRight),
        "CENTERTOLEFT" => Some(ModelConditionFlags::CenterToLeft),
        "RIGHTTOCENTER" => Some(ModelConditionFlags::RightToCenter),
        "LEFTTOCENTER" => Some(ModelConditionFlags::LeftToCenter),
        "PACKING" => Some(ModelConditionFlags::Packing),
        "UNPACKING" => Some(ModelConditionFlags::Unpacking),
        "FIRINGB" => Some(ModelConditionFlags::FiringB),
        "FIRINGC" => Some(ModelConditionFlags::FiringC),
        "BETWEENFIRINGSHOTSB" => Some(ModelConditionFlags::BetweenFiringShotsB),
        "BETWEENFIRINGSHOTSC" => Some(ModelConditionFlags::BetweenFiringShotsC),
        "RELOADINGB" => Some(ModelConditionFlags::ReloadingB),
        "RELOADINGC" => Some(ModelConditionFlags::ReloadingC),
        "ACTIVELYCONSTRUCTING" => Some(ModelConditionFlags::ActivelyConstructing),
        "RADAREXTENDING" => Some(ModelConditionFlags::RadarExtending),
        "RADARUPGRADED" => Some(ModelConditionFlags::RadarUpgraded),
        "AFLAME" => Some(ModelConditionFlags::Aflame),
        "SMOLDERING" => Some(ModelConditionFlags::Smoldering),
        "BURNED" => Some(ModelConditionFlags::Burned),
        "DOOR1WAITINGTOCLOSE" => Some(ModelConditionFlags::Door1WaitingToClose),
        "DOOR2WAITINGTOCLOSE" => Some(ModelConditionFlags::Door2WaitingToClose),
        "DOOR3WAITINGTOCLOSE" => Some(ModelConditionFlags::Door3WaitingToClose),
        "LOADED" => Some(ModelConditionFlags::Loaded),
        "ARMORSETCRATEUPGRADEONE" => Some(ModelConditionFlags::ArmorsetCrateUpgradeOne),
        "ARMORSETCRATEUPGRADETWO" => Some(ModelConditionFlags::ArmorsetCrateUpgradeTwo),
        "DISGUISED" => Some(ModelConditionFlags::DISGUISED),
        "TOPPLED" => Some(ModelConditionFlags::TOPPLED),
        "FLOODED" => Some(ModelConditionFlags::FLOODED),
        "POSTCOLLAPSE" => Some(ModelConditionFlags::POST_COLLAPSE),
        "JETAFTERBURNER" => Some(ModelConditionFlags::JETAFTERBURNER),
        "JETEXHAUST" => Some(ModelConditionFlags::JETEXHAUST),
        "PREORDER" => Some(ModelConditionFlags::PREORDER),
        "ENEMYNEAR" => Some(ModelConditionFlags::ENEMYNEAR),
        "STUNNEDFLAILING" => Some(ModelConditionFlags::STUNNED_FLAILING),
        "STUNNED" => Some(ModelConditionFlags::STUNNED),
        "FREEFALL" => Some(ModelConditionFlags::FREEFALL),
        "PRONE" => Some(ModelConditionFlags::PRONE),
        "PANICKING" => Some(ModelConditionFlags::PANICKING),
        "GARRISONED" => Some(ModelConditionFlags::GARRISONED),
        "USER1" => Some(ModelConditionFlags::USER_1),
        "USER2" => Some(ModelConditionFlags::USER_2),
        "BETWEENFIRINGSHOTSA" => Some(ModelConditionFlags::BetweenFiringShotsA),
        "RELOADINGA" => Some(ModelConditionFlags::ReloadingA),
        "PREATTACKA" => Some(ModelConditionFlags::PreAttackA),
        "USINGWEAPONA" => Some(ModelConditionFlags::UsingWeaponA),
        "PREATTACKB" => Some(ModelConditionFlags::PreAttackB),
        "USINGWEAPONB" => Some(ModelConditionFlags::UsingWeaponB),
        "PREATTACKC" => Some(ModelConditionFlags::PreAttackC),
        "USINGWEAPONC" => Some(ModelConditionFlags::UsingWeaponC),
        "DOCKING" => Some(ModelConditionFlags::DOCKING),
        "DOCKINGBEGINNING" => Some(ModelConditionFlags::DOCKING_BEGINNING),
        "DOCKINGACTIVE" => Some(ModelConditionFlags::DOCKING_ACTIVE),
        "DOCKINGENDING" => Some(ModelConditionFlags::DOCKING_ENDING),
        "CLIMBING" => Some(ModelConditionFlags::CLIMBING),
        "RAPPELLING" => Some(ModelConditionFlags::RAPPELLING),
        "RIDER1" => Some(ModelConditionFlags::RIDER1),
        "RIDER2" => Some(ModelConditionFlags::RIDER2),
        "RIDER3" => Some(ModelConditionFlags::RIDER3),
        "RIDER4" => Some(ModelConditionFlags::RIDER4),
        "RIDER5" => Some(ModelConditionFlags::RIDER5),
        "RIDER6" => Some(ModelConditionFlags::RIDER6),
        "RIDER7" => Some(ModelConditionFlags::RIDER7),
        "RIDER8" => Some(ModelConditionFlags::RIDER8),
        "SPECIALCHEERING" => Some(ModelConditionFlags::SPECIAL_CHEERING),
        "SPECIALDAMAGED" => Some(ModelConditionFlags::SPECIAL_DAMAGED),
        "ATTACKING" => Some(ModelConditionFlags::ATTACKING),
        "DYING" => Some(ModelConditionFlags::DYING),
        "CARRYING" => Some(ModelConditionFlags::CARRYING),
        "DEPLOYED" => Some(ModelConditionFlags::DEPLOYED),
        "OVERWATER" => Some(ModelConditionFlags::OVER_WATER),
        "SOLD" => Some(ModelConditionFlags::SOLD),
        "ARMED" => Some(ModelConditionFlags::ARMED),
        "SECONDLIFE" => Some(ModelConditionFlags::SECOND_LIFE),
        "JAMMED" => Some(ModelConditionFlags::JAMMED),
        "WEAPONSETVETERAN" => Some(ModelConditionFlags::WEAPONSET_VETERAN),
        "WEAPONSETELITE" => Some(ModelConditionFlags::WEAPONSET_ELITE),
        "WEAPONSETHERO" => Some(ModelConditionFlags::WEAPONSET_HERO),
        "WEAPONSETCRATEUPGRADEONE" => Some(ModelConditionFlags::WEAPONSET_CRATEUPGRADE_ONE),
        "WEAPONSETCRATEUPGRADETWO" => Some(ModelConditionFlags::WEAPONSET_CRATEUPGRADE_TWO),
        "WEAPONSETPLAYERUPGRADE" => Some(ModelConditionFlags::WEAPONSET_PLAYER_UPGRADE),
        _ => None,
    }
}
