//! Authored module data for GrantStealthBehavior.

use crate::kind_of::classic::parse_kind_of_mask;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_particle_sys::ParticleSystemTemplate;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use std::sync::Arc;

const KIND_OF_MASK_ALL: u128 = !0;

/// Module data for GrantStealthBehavior.
#[derive(Clone, Debug)]
pub struct GrantStealthBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub start_radius: f32,
    pub final_radius: f32,
    pub radius_grow_rate: f32,
    pub kind_of: u128,
    pub radius_particle_system_tmpl: Option<Arc<ParticleSystemTemplate>>,
}

impl Default for GrantStealthBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            start_radius: 0.0,
            final_radius: 200.0,
            radius_grow_rate: 10.0,
            kind_of: KIND_OF_MASK_ALL,
            radius_particle_system_tmpl: None,
        }
    }
}

impl ModuleData for GrantStealthBehaviorModuleData {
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

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens
        .iter()
        .copied()
        .find(|token| !token.is_empty() && *token != "=")
}

fn value_tokens<'a>(tokens: &'a [&'a str]) -> impl Iterator<Item = &'a str> + 'a {
    tokens
        .iter()
        .copied()
        .filter(|token| !token.is_empty() && *token != "=")
}

fn parse_real_field(target: &mut f32, tokens: &[&str]) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    *target = value.parse::<f32>().map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_start_radius_field(
    _ini: &mut INI,
    data: &mut GrantStealthBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_real_field(&mut data.start_radius, tokens)
}

fn parse_final_radius_field(
    _ini: &mut INI,
    data: &mut GrantStealthBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_real_field(&mut data.final_radius, tokens)
}

fn parse_radius_grow_rate_field(
    _ini: &mut INI,
    data: &mut GrantStealthBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_real_field(&mut data.radius_grow_rate, tokens)
}

fn parse_kind_of_field(
    _ini: &mut INI,
    data: &mut GrantStealthBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<_> = value_tokens(tokens).collect();
    data.kind_of = parse_kind_of_mask(&values);
    Ok(())
}

fn parse_radius_particle_system_name_field(
    _ini: &mut INI,
    data: &mut GrantStealthBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    if value.eq_ignore_ascii_case("none") {
        data.radius_particle_system_tmpl = None;
    } else {
        data.radius_particle_system_tmpl = Some(Arc::new(ParticleSystemTemplate::new(
            AsciiString::from(value),
        )));
    }
    Ok(())
}

pub const GRANT_STEALTH_BEHAVIOR_FIELDS: &[FieldParse<GrantStealthBehaviorModuleData>] = &[
    FieldParse {
        token: "StartRadius",
        parse: parse_start_radius_field,
    },
    FieldParse {
        token: "FinalRadius",
        parse: parse_final_radius_field,
    },
    FieldParse {
        token: "RadiusGrowRate",
        parse: parse_radius_grow_rate_field,
    },
    FieldParse {
        token: "KindOf",
        parse: parse_kind_of_field,
    },
    FieldParse {
        token: "RadiusParticleSystemName",
        parse: parse_radius_particle_system_name_field,
    },
];

impl GrantStealthBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, GRANT_STEALTH_BEHAVIOR_FIELDS)
    }
}
