//! Authored module data and INI field tables for direct `OpenContain` children:
//! `CaveContain`, `GarrisonContain`, `HealContain`, `MobNexusContain`,
//! `TunnelContain`, and `ParachuteContain`.
//!
//! Moved from `GameLogic/src/object/contain/{cave_contain,garrison_contain/types_and_data,heal_contain,mob_nexus_contain,tunnel_contain,parachute_contain}.rs`.
//! `ParachuteContainModuleData::parachute_open_sound` stores the raw authored
//! event name token (`Option<String>`), matching
//! `OpenContainModuleData::{enter_sound, exit_sound}`; runtime `TheAudio`
//! playback remains in `GameLogic`.

use std::any::Any;

use crate::garrison::InitialRoster;
use crate::kind_of::classic::KindOf;
use crate::object::open_contain::{OPEN_CONTAIN_FIELDS, OpenContainModuleData};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

fn parse_with_fields_allow_unknown<T>(
    config: &str,
    data: &mut T,
    fields: &[FieldParse<T>],
) -> Result<(), INIError> {
    let mut ini = INI::new();
    ini.with_inline_source(config, |ini| {
        ini.init_from_ini_with_fields_allow_unknown(data, fields)
    })
}

/// Configuration data for CaveContain module.
#[derive(Debug, Clone)]
pub struct CaveContainModuleData {
    /// Configuration from parent OpenContain.
    pub base: OpenContainModuleData,
    /// Cave index for grouping - by default all caves are grouped as index 0.
    pub cave_index_data: i32,
}

impl Default for CaveContainModuleData {
    fn default() -> Self {
        Self {
            base: Default::default(),
            cave_index_data: 0, // By default, all Caves will be grouped together as number 0
        }
    }
}

impl ModuleData for CaveContainModuleData {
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

impl CaveContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            CAVE_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, CAVE_CONTAIN_FIELDS)
    }
}

fn parse_cave_index(
    _ini: &mut INI,
    data: &mut CaveContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.cave_index_data = INI::parse_int(token)?;
    Ok(())
}

const CAVE_CONTAIN_FIELDS: &[FieldParse<CaveContainModuleData>] = &[FieldParse {
    token: "CaveIndex",
    parse: parse_cave_index,
}];

/// Configuration data for GarrisonContain module.
#[derive(Debug, Clone)]
pub struct GarrisonContainModuleData {
    /// Configuration from parent OpenContain.
    pub base: OpenContainModuleData,
    /// Whether to heal contained objects.
    pub do_heal_objects: bool,
    /// Number of frames for full heal.
    pub frames_for_full_heal: f32,
    /// Whether this is a mobile garrison.
    pub mobile_garrison: bool,
    /// Whether immune to clear building attacks (toxins/fire).
    pub immune_to_clear_building_attacks: bool,
    /// Whether this is an enclosing container.
    pub is_enclosing_container: bool,
    /// Initial roster of units.
    pub initial_roster: InitialRoster,
}

impl Default for GarrisonContainModuleData {
    fn default() -> Self {
        let mut base = OpenContainModuleData::default();
        base.allow_inside_kind_of = KindOf::Infantry.cpp_mask();

        Self {
            base,
            do_heal_objects: false,
            frames_for_full_heal: 1.0,
            mobile_garrison: false,
            immune_to_clear_building_attacks: false,
            is_enclosing_container: true, // Sensible default for garrison containers
            initial_roster: Default::default(),
        }
    }
}

impl ModuleData for GarrisonContainModuleData {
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

impl GarrisonContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            GARRISON_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, GARRISON_CONTAIN_FIELDS)
    }
}

fn parse_mobile_garrison(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.mobile_garrison = INI::parse_bool(token)?;
    Ok(())
}

fn parse_heal_objects(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.do_heal_objects = INI::parse_bool(token)?;
    Ok(())
}

fn parse_garrison_time_for_full_heal(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.frames_for_full_heal = INI::parse_duration_real(token)?;
    Ok(())
}

fn parse_initial_roster(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.initial_roster = InitialRoster::parse_from_tokens(tokens)?;
    Ok(())
}

fn parse_immune_to_clear_building_attacks(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.immune_to_clear_building_attacks = INI::parse_bool(token)?;
    Ok(())
}

fn parse_is_enclosing_container(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.is_enclosing_container = INI::parse_bool(token)?;
    Ok(())
}

const GARRISON_CONTAIN_FIELDS: &[FieldParse<GarrisonContainModuleData>] = &[
    FieldParse {
        token: "MobileGarrison",
        parse: parse_mobile_garrison,
    },
    FieldParse {
        token: "HealObjects",
        parse: parse_heal_objects,
    },
    FieldParse {
        token: "TimeForFullHeal",
        parse: parse_garrison_time_for_full_heal,
    },
    FieldParse {
        token: "InitialRoster",
        parse: parse_initial_roster,
    },
    FieldParse {
        token: "ImmuneToClearBuildingAttacks",
        parse: parse_immune_to_clear_building_attacks,
    },
    FieldParse {
        token: "IsEnclosingContainer",
        parse: parse_is_enclosing_container,
    },
];

/// Configuration data for HealContain module.
#[derive(Debug, Clone)]
pub struct HealContainModuleData {
    /// Configuration from parent OpenContain.
    pub base: OpenContainModuleData,
    /// Time in frames for something to become fully healed.
    pub frames_for_full_heal: u32,
}

impl Default for HealContainModuleData {
    fn default() -> Self {
        Self {
            base: Default::default(),
            frames_for_full_heal: 0,
        }
    }
}

impl ModuleData for HealContainModuleData {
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

impl HealContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            HEAL_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, HEAL_CONTAIN_FIELDS)
    }
}

fn parse_heal_time_for_full_heal(
    _ini: &mut INI,
    data: &mut HealContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.frames_for_full_heal = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

const HEAL_CONTAIN_FIELDS: &[FieldParse<HealContainModuleData>] = &[FieldParse {
    token: "TimeForFullHeal",
    parse: parse_heal_time_for_full_heal,
}];

/// Initial payload configuration for MobNexusContain.
#[derive(Debug, Clone, Default)]
pub struct InitialPayload {
    pub name: String,
    pub count: i32,
}

/// Configuration data for MobNexusContain module.
#[derive(Debug, Clone)]
pub struct MobNexusContainModuleData {
    /// Configuration from parent OpenContain.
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
    /// Scatter nearby units on exit.
    pub scatter_nearby_on_exit: bool,
    /// Orient like container on exit.
    pub orient_like_container_on_exit: bool,
    /// Keep container velocity on exit.
    pub keep_container_velocity_on_exit: bool,
}

impl Default for MobNexusContainModuleData {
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
            scatter_nearby_on_exit: true,
            orient_like_container_on_exit: false,
            keep_container_velocity_on_exit: false,
        }
    }
}

impl ModuleData for MobNexusContainModuleData {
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

impl MobNexusContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            MOB_NEXUS_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, MOB_NEXUS_CONTAIN_FIELDS)
    }
}

fn parse_slot_capacity(
    _ini: &mut INI,
    data: &mut MobNexusContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.slot_capacity = INI::parse_int(token)?;
    Ok(())
}

fn parse_scatter_nearby_on_exit(
    _ini: &mut INI,
    data: &mut MobNexusContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.scatter_nearby_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_orient_like_container_on_exit(
    _ini: &mut INI,
    data: &mut MobNexusContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.orient_like_container_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_keep_container_velocity_on_exit(
    _ini: &mut INI,
    data: &mut MobNexusContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.keep_container_velocity_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_exit_bone(
    _ini: &mut INI,
    data: &mut MobNexusContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.exit_bone = INI::parse_ascii_string(token)?;
    Ok(())
}

fn parse_exit_pitch_rate(
    _ini: &mut INI,
    data: &mut MobNexusContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.exit_pitch_rate = INI::parse_angular_velocity_real(token)?;
    Ok(())
}

fn parse_initial_payload(
    _ini: &mut INI,
    data: &mut MobNexusContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = tokens.first().ok_or(INIError::InvalidData)?;
    let count = match tokens.get(1) {
        Some(token) => INI::parse_int(token)?,
        None => 1,
    };
    data.initial_payload.name = (*name).to_string();
    data.initial_payload.count = count;
    Ok(())
}

fn parse_health_regen_percent_per_sec(
    _ini: &mut INI,
    data: &mut MobNexusContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.health_regen = INI::parse_real(token)?;
    Ok(())
}

const MOB_NEXUS_CONTAIN_FIELDS: &[FieldParse<MobNexusContainModuleData>] = &[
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
];

/// Configuration data for TunnelContain module.
#[derive(Debug, Clone)]
pub struct TunnelContainModuleData {
    /// Configuration from parent OpenContain.
    pub base: OpenContainModuleData,
    /// Time in frames for something to become fully healed.
    pub frames_for_full_heal: f32,
}

impl Default for TunnelContainModuleData {
    fn default() -> Self {
        let mut base = OpenContainModuleData::default();
        base.allow_inside_kind_of = KindOf::Infantry.cpp_mask();

        Self {
            base,
            frames_for_full_heal: 1.0,
        }
    }
}

impl ModuleData for TunnelContainModuleData {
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

impl TunnelContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            TUNNEL_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, TUNNEL_CONTAIN_FIELDS)
    }
}

fn parse_tunnel_time_for_full_heal(
    _ini: &mut INI,
    data: &mut TunnelContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.frames_for_full_heal = INI::parse_duration_real(token)?;
    Ok(())
}

const TUNNEL_CONTAIN_FIELDS: &[FieldParse<TunnelContainModuleData>] = &[FieldParse {
    token: "TimeForFullHeal",
    parse: parse_tunnel_time_for_full_heal,
}];

/// Configuration data for ParachuteContain module.
#[derive(Debug, Clone)]
pub struct ParachuteContainModuleData {
    /// Configuration from parent OpenContain.
    pub base: OpenContainModuleData,
    /// Max pitch rate.
    pub pitch_rate_max: f32,
    /// Max roll rate.
    pub roll_rate_max: f32,
    /// Low altitude damping.
    pub low_altitude_damping: f32,
    /// Deploy the parachute when we have traveled this far.
    pub para_open_dist: f32,
    /// Free fall damage percent.
    pub free_fall_damage_percent: f32,
    /// Kill when landing in water slop threshold.
    pub kill_when_landing_in_water_slop: f32,
    /// Parachute open sound event name.
    pub parachute_open_sound: Option<String>,
}

impl Default for ParachuteContainModuleData {
    fn default() -> Self {
        Self {
            base: Default::default(),
            pitch_rate_max: 0.0,
            roll_rate_max: 0.0,
            low_altitude_damping: 0.2,
            para_open_dist: 0.0,
            free_fall_damage_percent: 0.5,
            kill_when_landing_in_water_slop: 10.0,
            parachute_open_sound: None,
        }
    }
}

impl ModuleData for ParachuteContainModuleData {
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

impl ParachuteContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            PARACHUTE_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        parse_with_fields_allow_unknown(config, self, PARACHUTE_CONTAIN_FIELDS)
    }
}

fn parse_pitch_rate_max(
    _ini: &mut INI,
    data: &mut ParachuteContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.pitch_rate_max = INI::parse_angular_velocity_real(token)?;
    Ok(())
}

fn parse_roll_rate_max(
    _ini: &mut INI,
    data: &mut ParachuteContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.roll_rate_max = INI::parse_angular_velocity_real(token)?;
    Ok(())
}

fn parse_low_altitude_damping(
    _ini: &mut INI,
    data: &mut ParachuteContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.low_altitude_damping = INI::parse_real(token)?;
    Ok(())
}

fn parse_parachute_open_dist(
    _ini: &mut INI,
    data: &mut ParachuteContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.para_open_dist = INI::parse_real(token)?;
    Ok(())
}

fn parse_kill_when_landing_in_water_slop(
    _ini: &mut INI,
    data: &mut ParachuteContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.kill_when_landing_in_water_slop = INI::parse_real(token)?;
    Ok(())
}

fn parse_free_fall_damage_percent(
    _ini: &mut INI,
    data: &mut ParachuteContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.free_fall_damage_percent = INI::parse_percent_to_real(token)?;
    Ok(())
}

fn parse_parachute_open_sound(
    _ini: &mut INI,
    data: &mut ParachuteContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    if token.eq_ignore_ascii_case("NONE") {
        data.parachute_open_sound = None;
    } else {
        data.parachute_open_sound = Some((*token).to_string());
    }
    Ok(())
}

const PARACHUTE_CONTAIN_FIELDS: &[FieldParse<ParachuteContainModuleData>] = &[
    FieldParse {
        token: "PitchRateMax",
        parse: parse_pitch_rate_max,
    },
    FieldParse {
        token: "RollRateMax",
        parse: parse_roll_rate_max,
    },
    FieldParse {
        token: "LowAltitudeDamping",
        parse: parse_low_altitude_damping,
    },
    FieldParse {
        token: "ParachuteOpenDist",
        parse: parse_parachute_open_dist,
    },
    FieldParse {
        token: "KillWhenLandingInWaterSlop",
        parse: parse_kill_when_landing_in_water_slop,
    },
    FieldParse {
        token: "FreeFallDamagePercent",
        parse: parse_free_fall_damage_percent,
    },
    FieldParse {
        token: "ParachuteOpenSound",
        parse: parse_parachute_open_sound,
    },
];
