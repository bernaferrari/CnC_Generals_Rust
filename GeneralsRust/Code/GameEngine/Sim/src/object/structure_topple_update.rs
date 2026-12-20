//! Authored module data for `StructureToppleUpdate`.

use crate::damage::DamageTypeFlags;
use crate::damage::flag_parsing::{
    parse_damage_type_flags_tokens, parse_death_type_flags_tokens,
    parse_veterancy_level_flags_tokens,
};
use crate::object::die_module_data::{DieMuxData, parse_object_status_mask_tokens};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Real, UnsignedInt};
use std::any::Any;

const ST_PHASE_COUNT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureTopplePhaseType {
    Initial = 0,
    Delay = 1,
    Final = 2,
}

impl StructureTopplePhaseType {
    pub const COUNT: usize = ST_PHASE_COUNT;

    pub fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Debug)]
pub struct FXBoneInfo {
    pub bone_name: AsciiString,
    pub particle_system_template: Option<AsciiString>,
}

#[derive(Clone, Debug)]
pub struct AngleFXInfo {
    pub angle: Real,
    pub fx_list: Option<String>,
}

#[derive(Clone, Debug)]
pub struct StructureToppleUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub die_mux_data: DieMuxData,
    pub min_topple_delay: UnsignedInt,
    pub max_topple_delay: UnsignedInt,
    pub structural_integrity: Real,
    pub structural_decay: Real,
    pub damage_fx_types: DamageTypeFlags,
    pub topple_start_fx_list: Option<String>,
    pub topple_delay_fx_list: Option<String>,
    pub topple_fx_list: Option<String>,
    pub topple_done_fx_list: Option<String>,
    pub crushing_fx_list: Option<String>,
    pub crushing_weapon_name: AsciiString,
    pub min_topple_burst_delay: UnsignedInt,
    pub max_topple_burst_delay: UnsignedInt,
    pub ocls: [Vec<Option<String>>; StructureTopplePhaseType::COUNT],
    pub ocl_count: [UnsignedInt; StructureTopplePhaseType::COUNT],
    pub fx_bones: Vec<FXBoneInfo>,
    pub angle_fx: Vec<AngleFXInfo>,
}

impl Default for StructureToppleUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            die_mux_data: DieMuxData::default(),
            min_topple_delay: 0,
            max_topple_delay: 0,
            structural_integrity: 0.1,
            structural_decay: 0.0,
            damage_fx_types: DamageTypeFlags::all_flags(),
            topple_start_fx_list: None,
            topple_delay_fx_list: None,
            topple_fx_list: None,
            topple_done_fx_list: None,
            crushing_fx_list: None,
            crushing_weapon_name: AsciiString::new(),
            min_topple_burst_delay: 0,
            max_topple_burst_delay: 0,
            ocls: std::array::from_fn(|_| Vec::new()),
            ocl_count: [1; StructureTopplePhaseType::COUNT],
            fx_bones: Vec::new(),
            angle_fx: Vec::new(),
        }
    }
}

impl ModuleData for StructureToppleUpdateModuleData {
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

impl StructureToppleUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, STRUCTURE_TOPPLE_UPDATE_FIELDS)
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

fn parse_min_topple_delay(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_topple_delay = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_max_topple_delay(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_topple_delay = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_min_topple_burst_delay(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_topple_burst_delay = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_max_topple_burst_delay(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_topple_burst_delay = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_structural_integrity(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.structural_integrity = INI::parse_real(value)?;
    Ok(())
}

fn parse_structural_decay(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.structural_decay = INI::parse_real(value)?;
    Ok(())
}

fn parse_damage_fx_types(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.damage_fx_types = parse_damage_type_flags_tokens(&values)?;
    Ok(())
}

fn parse_fx_list(data_field: &mut Option<String>, tokens: &[&str]) -> Result<(), INIError> {
    let token = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    *data_field = (!token.eq_ignore_ascii_case("NONE")).then(|| token.to_string());
    Ok(())
}

fn parse_topple_fx(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_fx_list(&mut data.topple_fx_list, tokens)
}

fn parse_topple_delay_fx(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_fx_list(&mut data.topple_delay_fx_list, tokens)
}

fn parse_topple_start_fx(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_fx_list(&mut data.topple_start_fx_list, tokens)
}

fn parse_topple_done_fx(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_fx_list(&mut data.topple_done_fx_list, tokens)
}

fn parse_crushing_fx(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_fx_list(&mut data.crushing_fx_list, tokens)
}

fn parse_crushing_weapon_name(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.crushing_weapon_name = AsciiString::from(token);
    Ok(())
}

fn parse_topple_phase(token: &str) -> Option<StructureTopplePhaseType> {
    match token.to_ascii_uppercase().as_str() {
        "INITIAL" => Some(StructureTopplePhaseType::Initial),
        "DELAY" => Some(StructureTopplePhaseType::Delay),
        "FINAL" => Some(StructureTopplePhaseType::Final),
        _ => None,
    }
}

fn parse_phase_ocl(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut values = value_tokens(tokens);
    let phase_token = values.next().ok_or(INIError::InvalidData)?;
    let Some(phase) = parse_topple_phase(phase_token) else {
        return Err(INIError::InvalidData);
    };
    for token in values.map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let ocl = (!token.eq_ignore_ascii_case("NONE")).then(|| token.to_string());
        data.ocls[phase.idx()].push(ocl);
    }
    Ok(())
}

fn parse_angle_fx(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut values = value_tokens(tokens);
    let angle_token = values.next().ok_or(INIError::InvalidData)?;
    let fx_token = values.next().ok_or(INIError::InvalidData)?;
    let angle_degrees = INI::parse_real(angle_token)?;
    let angle_radians = angle_degrees * std::f32::consts::PI / 180.0;
    let fx_list = (!fx_token.eq_ignore_ascii_case("NONE")).then(|| fx_token.to_string());
    data.angle_fx.push(AngleFXInfo {
        angle: angle_radians,
        fx_list,
    });
    Ok(())
}

fn parse_death_types(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.die_mux_data.death_types = parse_death_type_flags_tokens(&values)?;
    Ok(())
}

fn parse_veterancy_levels(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.die_mux_data.veterancy_levels = parse_veterancy_level_flags_tokens(&values)?;
    Ok(())
}

fn parse_exempt_status(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.die_mux_data.exempt_status = parse_object_status_mask_tokens(&values)?;
    Ok(())
}

fn parse_required_status(
    _ini: &mut INI,
    data: &mut StructureToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.die_mux_data.required_status = parse_object_status_mask_tokens(&values)?;
    Ok(())
}

const STRUCTURE_TOPPLE_UPDATE_FIELDS: &[FieldParse<StructureToppleUpdateModuleData>] = &[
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
        token: "MinToppleDelay",
        parse: parse_min_topple_delay,
    },
    FieldParse {
        token: "MaxToppleDelay",
        parse: parse_max_topple_delay,
    },
    FieldParse {
        token: "MinToppleBurstDelay",
        parse: parse_min_topple_burst_delay,
    },
    FieldParse {
        token: "MaxToppleBurstDelay",
        parse: parse_max_topple_burst_delay,
    },
    FieldParse {
        token: "StructuralIntegrity",
        parse: parse_structural_integrity,
    },
    FieldParse {
        token: "StructuralDecay",
        parse: parse_structural_decay,
    },
    FieldParse {
        token: "DamageFXTypes",
        parse: parse_damage_fx_types,
    },
    FieldParse {
        token: "TopplingFX",
        parse: parse_topple_fx,
    },
    FieldParse {
        token: "ToppleDelayFX",
        parse: parse_topple_delay_fx,
    },
    FieldParse {
        token: "ToppleStartFX",
        parse: parse_topple_start_fx,
    },
    FieldParse {
        token: "ToppleDoneFX",
        parse: parse_topple_done_fx,
    },
    FieldParse {
        token: "CrushingFX",
        parse: parse_crushing_fx,
    },
    FieldParse {
        token: "CrushingWeaponName",
        parse: parse_crushing_weapon_name,
    },
    FieldParse {
        token: "OCL",
        parse: parse_phase_ocl,
    },
    FieldParse {
        token: "AngleFX",
        parse: parse_angle_fx,
    },
];
