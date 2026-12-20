//! Authored module data for `StructureCollapseUpdate`.

use crate::damage::flag_parsing::{
    parse_death_type_flags_tokens, parse_veterancy_level_flags_tokens,
};
use crate::object::die_module_data::{DieMuxData, parse_object_status_mask_tokens};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Real, UnsignedInt};
use std::any::Any;

pub const SC_PHASE_COUNT: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureCollapsePhaseType {
    Initial = 0,
    Delay = 1,
    Burst = 2,
    Final = 3,
}

impl StructureCollapsePhaseType {
    pub const COUNT: usize = SC_PHASE_COUNT;

    pub fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Debug)]
pub struct StructureCollapseUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub die_mux_data: DieMuxData,
    pub min_collapse_delay: UnsignedInt,
    pub max_collapse_delay: UnsignedInt,
    pub min_burst_delay: UnsignedInt,
    pub max_burst_delay: UnsignedInt,
    pub collapse_damping: Real,
    pub max_shudder: Real,
    pub big_burst_frequency: i32,
    pub ocls: [Vec<Option<String>>; StructureCollapsePhaseType::COUNT],
    pub fxs: [Vec<Option<String>>; StructureCollapsePhaseType::COUNT],
    pub ocl_count: [UnsignedInt; StructureCollapsePhaseType::COUNT],
    pub fx_count: [UnsignedInt; StructureCollapsePhaseType::COUNT],
}

impl Default for StructureCollapseUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            die_mux_data: DieMuxData::default(),
            min_collapse_delay: 0,
            max_collapse_delay: 0,
            min_burst_delay: 9999,
            max_burst_delay: 0,
            collapse_damping: 0.0,
            max_shudder: 0.0,
            big_burst_frequency: 0,
            ocls: std::array::from_fn(|_| Vec::new()),
            fxs: std::array::from_fn(|_| Vec::new()),
            ocl_count: [1; StructureCollapsePhaseType::COUNT],
            fx_count: [1; StructureCollapsePhaseType::COUNT],
        }
    }
}

impl ModuleData for StructureCollapseUpdateModuleData {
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

impl StructureCollapseUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, STRUCTURE_COLLAPSE_UPDATE_FIELDS)
    }
}

#[inline]
fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn value_tokens<'a>(tokens: &'a [&'a str]) -> impl Iterator<Item = &'a str> + 'a {
    tokens.iter().copied().filter(|token| *token != "=")
}

fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let token = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_min_collapse_delay(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_collapse_delay = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_max_collapse_delay(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_collapse_delay = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_min_burst_delay(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_burst_delay = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_max_burst_delay(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_burst_delay = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_collapse_damping(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.collapse_damping = INI::parse_real(value)?;
    Ok(())
}

fn parse_max_shudder(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.max_shudder = INI::parse_real(value)?;
    Ok(())
}

fn parse_big_burst_frequency(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.big_burst_frequency = value.parse().map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_collapse_phase(token: &str) -> Option<StructureCollapsePhaseType> {
    match token.to_ascii_uppercase().as_str() {
        "INITIAL" => Some(StructureCollapsePhaseType::Initial),
        "DELAY" => Some(StructureCollapsePhaseType::Delay),
        "BURST" => Some(StructureCollapsePhaseType::Burst),
        "FINAL" => Some(StructureCollapsePhaseType::Final),
        _ => None,
    }
}

fn parse_phase_fx(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut values = value_tokens(tokens);
    let phase_token = values.next().ok_or(INIError::InvalidData)?;
    let Some(phase) = parse_collapse_phase(phase_token) else {
        return Err(INIError::InvalidData);
    };
    for name in values.map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let fx = (!name.eq_ignore_ascii_case("NONE")).then(|| name.to_string());
        data.fxs[phase.idx()].push(fx);
    }
    Ok(())
}

fn parse_phase_ocl(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut values = value_tokens(tokens);
    let phase_token = values.next().ok_or(INIError::InvalidData)?;
    let Some(phase) = parse_collapse_phase(phase_token) else {
        return Err(INIError::InvalidData);
    };
    for name in values.map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let ocl = (!name.eq_ignore_ascii_case("NONE")).then(|| name.to_string());
        data.ocls[phase.idx()].push(ocl);
    }
    Ok(())
}

fn parse_death_types(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.die_mux_data.death_types = parse_death_type_flags_tokens(&values)?;
    Ok(())
}

fn parse_veterancy_levels(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.die_mux_data.veterancy_levels = parse_veterancy_level_flags_tokens(&values)?;
    Ok(())
}

fn parse_exempt_status(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.die_mux_data.exempt_status = parse_object_status_mask_tokens(&values)?;
    Ok(())
}

fn parse_required_status(
    _ini: &mut INI,
    data: &mut StructureCollapseUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.die_mux_data.required_status = parse_object_status_mask_tokens(&values)?;
    Ok(())
}

const STRUCTURE_COLLAPSE_UPDATE_FIELDS: &[FieldParse<StructureCollapseUpdateModuleData>] = &[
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
    FieldParse {
        token: "MinCollapseDelay",
        parse: parse_min_collapse_delay,
    },
    FieldParse {
        token: "MaxCollapseDelay",
        parse: parse_max_collapse_delay,
    },
    FieldParse {
        token: "MinBurstDelay",
        parse: parse_min_burst_delay,
    },
    FieldParse {
        token: "MaxBurstDelay",
        parse: parse_max_burst_delay,
    },
    FieldParse {
        token: "CollapseDamping",
        parse: parse_collapse_damping,
    },
    FieldParse {
        token: "MaxShudder",
        parse: parse_max_shudder,
    },
    FieldParse {
        token: "BigBurstFrequency",
        parse: parse_big_burst_frequency,
    },
    FieldParse {
        token: "OCL",
        parse: parse_phase_ocl,
    },
    FieldParse {
        token: "FXList",
        parse: parse_phase_fx,
    },
];
