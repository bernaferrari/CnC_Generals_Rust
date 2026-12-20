//! Authored module data for HordeUpdate.

use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Int, Real, UnsignedInt};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HordeActionType {
    Horde = 0,
}

/// Authored parameters for HordeUpdate.
#[derive(Clone, Debug)]
pub struct HordeUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub update_rate: UnsignedInt,
    pub kindof: u128,
    pub min_count: Int,
    pub min_dist: Real,
    pub allies_only: Bool,
    pub exact_match: Bool,
    pub rub_off_radius: Real,
    pub action: HordeActionType,
    pub allowed_nationalism: Bool,
    pub flag_sub_obj_names: Vec<String>,
}

impl Default for HordeUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            update_rate: LOGICFRAMES_PER_SECOND as UnsignedInt,
            kindof: 0,
            min_count: 0,
            min_dist: 0.0,
            allies_only: true,
            exact_match: false,
            rub_off_radius: 20.0,
            action: HordeActionType::Horde,
            allowed_nationalism: true,
            flag_sub_obj_names: Vec::new(),
        }
    }
}

impl ModuleData for HordeUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl HordeUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, HORDE_UPDATE_FIELDS)
    }
}

fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_int(tokens: &[&str]) -> Result<Int, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    token.parse::<Int>().map_err(|_| INIError::InvalidData)
}

fn parse_real(tokens: &[&str]) -> Result<Real, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    INI::parse_real(token)
}

fn parse_bool(tokens: &[&str]) -> Result<Bool, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    INI::parse_bool(token)
}

fn parse_update_rate(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.update_rate = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_kindof(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.kindof = crate::kind_of::classic::parse_kind_of_mask(tokens);
    Ok(())
}

fn parse_min_count(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_count = parse_int(tokens)?;
    Ok(())
}

fn parse_min_dist(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_dist = parse_real(tokens)?;
    Ok(())
}

fn parse_rub_off_radius(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.rub_off_radius = parse_real(tokens)?;
    Ok(())
}

fn parse_allies_only(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.allies_only = parse_bool(tokens)?;
    Ok(())
}

fn parse_exact_match(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.exact_match = parse_bool(tokens)?;
    Ok(())
}

fn parse_allowed_nationalism(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.allowed_nationalism = parse_bool(tokens)?;
    Ok(())
}

fn parse_action(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    let idx =
        INI::parse_index_list(token, HORDE_ACTION_NAMES).map_err(|_| INIError::InvalidData)?;
    data.action = HORDE_ACTION_TYPES
        .get(idx)
        .copied()
        .unwrap_or(HordeActionType::Horde);
    Ok(())
}

fn parse_flag_sub_obj_names(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.flag_sub_obj_names = tokens
        .iter()
        .copied()
        .filter(|t| *t != "=")
        .map(|t| t.to_string())
        .collect();
    Ok(())
}

const HORDE_ACTION_TYPES: &[HordeActionType] = &[HordeActionType::Horde];
const HORDE_ACTION_NAMES: &[&str] = &["HORDE"];

const HORDE_UPDATE_FIELDS: &[FieldParse<HordeUpdateModuleData>] = &[
    FieldParse {
        token: "UpdateRate",
        parse: parse_update_rate,
    },
    FieldParse {
        token: "KindOf",
        parse: parse_kindof,
    },
    FieldParse {
        token: "Count",
        parse: parse_min_count,
    },
    FieldParse {
        token: "Radius",
        parse: parse_min_dist,
    },
    FieldParse {
        token: "RubOffRadius",
        parse: parse_rub_off_radius,
    },
    FieldParse {
        token: "AlliesOnly",
        parse: parse_allies_only,
    },
    FieldParse {
        token: "ExactMatch",
        parse: parse_exact_match,
    },
    FieldParse {
        token: "Action",
        parse: parse_action,
    },
    FieldParse {
        token: "FlagSubObjectNames",
        parse: parse_flag_sub_obj_names,
    },
    FieldParse {
        token: "AllowedNationalism",
        parse: parse_allowed_nationalism,
    },
];
