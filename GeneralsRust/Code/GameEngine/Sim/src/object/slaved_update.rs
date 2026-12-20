//! Authored module data for `SlavedUpdate` moved from
//! `GameLogic/src/object/update/slaved_update.rs`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Int, Real, UnsignedInt};
use std::any::Any;

#[derive(Debug, Clone)]
pub struct SlavedUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub guard_max_range: Int,
    pub guard_wander_range: Int,
    pub attack_range: Int,
    pub attack_wander_range: Int,
    pub scout_range: Int,
    pub scout_wander_range: Int,
    pub dist_to_target_to_grant_range_bonus: Int,
    pub repair_range: Int,
    pub repair_min_altitude: Real,
    pub repair_max_altitude: Real,
    pub repair_rate_per_second: Real,
    pub repair_when_health_below_percentage: Int,
    pub min_ready_frames: UnsignedInt,
    pub max_ready_frames: UnsignedInt,
    pub min_weld_frames: UnsignedInt,
    pub max_weld_frames: UnsignedInt,
    pub welding_sys_name: AsciiString,
    pub welding_fx_bone: AsciiString,
    pub stay_on_same_layer_as_master: Bool,
}

impl Default for SlavedUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            guard_max_range: 0,
            guard_wander_range: 0,
            attack_range: 0,
            attack_wander_range: 0,
            scout_range: 0,
            scout_wander_range: 0,
            dist_to_target_to_grant_range_bonus: 0,
            repair_range: 0,
            repair_min_altitude: 0.0,
            repair_max_altitude: 0.0,
            repair_rate_per_second: 0.0,
            repair_when_health_below_percentage: 0,
            min_ready_frames: 0,
            max_ready_frames: 0,
            min_weld_frames: 0,
            max_weld_frames: 0,
            welding_sys_name: AsciiString::new(),
            welding_fx_bone: AsciiString::new(),
            stay_on_same_layer_as_master: false,
        }
    }
}

impl ModuleData for SlavedUpdateModuleData {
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

impl SlavedUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SLAVED_UPDATE_FIELDS)
    }
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_int_field(tokens: &[&str]) -> Result<Int, INIError> {
    let token = first_value_token(tokens)?;
    INI::parse_int(token)
}

fn parse_real_field(tokens: &[&str]) -> Result<Real, INIError> {
    let token = first_value_token(tokens)?;
    INI::parse_real(token)
}

fn parse_duration_field(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let token = first_value_token(tokens)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_ascii_field(tokens: &[&str]) -> Result<AsciiString, INIError> {
    let token = first_value_token(tokens)?;
    let value = INI::parse_ascii_string(token)?;
    Ok(AsciiString::from(value.as_str()))
}

fn parse_bool_field(tokens: &[&str]) -> Result<Bool, INIError> {
    let token = first_value_token(tokens)?;
    INI::parse_bool(token)
}

fn parse_guard_max_range(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.guard_max_range = parse_int_field(tokens)?;
    Ok(())
}

fn parse_guard_wander_range(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.guard_wander_range = parse_int_field(tokens)?;
    Ok(())
}

fn parse_attack_range(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.attack_range = parse_int_field(tokens)?;
    Ok(())
}

fn parse_attack_wander_range(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.attack_wander_range = parse_int_field(tokens)?;
    Ok(())
}

fn parse_scout_range(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.scout_range = parse_int_field(tokens)?;
    Ok(())
}

fn parse_scout_wander_range(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.scout_wander_range = parse_int_field(tokens)?;
    Ok(())
}

fn parse_repair_range(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.repair_range = parse_int_field(tokens)?;
    Ok(())
}

fn parse_repair_min_altitude(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.repair_min_altitude = parse_real_field(tokens)?;
    Ok(())
}

fn parse_repair_max_altitude(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.repair_max_altitude = parse_real_field(tokens)?;
    Ok(())
}

fn parse_dist_to_target_to_grant_range_bonus(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.dist_to_target_to_grant_range_bonus = parse_int_field(tokens)?;
    Ok(())
}

fn parse_repair_rate_per_second(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.repair_rate_per_second = parse_real_field(tokens)?;
    Ok(())
}

fn parse_repair_when_health_below_percentage(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.repair_when_health_below_percentage = parse_int_field(tokens)?;
    Ok(())
}

fn parse_repair_min_ready_time(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_ready_frames = parse_duration_field(tokens)?;
    Ok(())
}

fn parse_repair_max_ready_time(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_ready_frames = parse_duration_field(tokens)?;
    Ok(())
}

fn parse_repair_min_weld_time(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_weld_frames = parse_duration_field(tokens)?;
    Ok(())
}

fn parse_repair_max_weld_time(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_weld_frames = parse_duration_field(tokens)?;
    Ok(())
}

fn parse_repair_welding_sys(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.welding_sys_name = parse_ascii_field(tokens)?;
    Ok(())
}

fn parse_repair_welding_fx_bone(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.welding_fx_bone = parse_ascii_field(tokens)?;
    Ok(())
}

fn parse_stay_on_same_layer_as_master(
    _ini: &mut INI,
    data: &mut SlavedUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.stay_on_same_layer_as_master = parse_bool_field(tokens)?;
    Ok(())
}

pub const SLAVED_UPDATE_FIELDS: &[FieldParse<SlavedUpdateModuleData>] = &[
    FieldParse {
        token: "GuardMaxRange",
        parse: parse_guard_max_range,
    },
    FieldParse {
        token: "GuardWanderRange",
        parse: parse_guard_wander_range,
    },
    FieldParse {
        token: "AttackRange",
        parse: parse_attack_range,
    },
    FieldParse {
        token: "AttackWanderRange",
        parse: parse_attack_wander_range,
    },
    FieldParse {
        token: "ScoutRange",
        parse: parse_scout_range,
    },
    FieldParse {
        token: "ScoutWanderRange",
        parse: parse_scout_wander_range,
    },
    FieldParse {
        token: "RepairRange",
        parse: parse_repair_range,
    },
    FieldParse {
        token: "RepairMinAltitude",
        parse: parse_repair_min_altitude,
    },
    FieldParse {
        token: "RepairMaxAltitude",
        parse: parse_repair_max_altitude,
    },
    FieldParse {
        token: "DistToTargetToGrantRangeBonus",
        parse: parse_dist_to_target_to_grant_range_bonus,
    },
    FieldParse {
        token: "RepairRatePerSecond",
        parse: parse_repair_rate_per_second,
    },
    FieldParse {
        token: "RepairWhenBelowHealth%",
        parse: parse_repair_when_health_below_percentage,
    },
    FieldParse {
        token: "RepairMinReadyTime",
        parse: parse_repair_min_ready_time,
    },
    FieldParse {
        token: "RepairMaxReadyTime",
        parse: parse_repair_max_ready_time,
    },
    FieldParse {
        token: "RepairMinWeldTime",
        parse: parse_repair_min_weld_time,
    },
    FieldParse {
        token: "RepairMaxWeldTime",
        parse: parse_repair_max_weld_time,
    },
    FieldParse {
        token: "RepairWeldingSys",
        parse: parse_repair_welding_sys,
    },
    FieldParse {
        token: "RepairWeldingFXBone",
        parse: parse_repair_welding_fx_bone,
    },
    FieldParse {
        token: "StayOnSameLayerAsMaster",
        parse: parse_stay_on_same_layer_as_master,
    },
];
