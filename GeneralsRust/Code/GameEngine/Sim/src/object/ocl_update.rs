//! Authored module data for `OCLUpdate`.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, UnsignedInt};
use std::any::Any;

#[derive(Debug, Clone)]
pub struct FactionOCLInfo {
    pub faction_name: String,
    pub ocl: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OCLUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub min_delay: UnsignedInt,
    pub max_delay: UnsignedInt,
    pub ocl: Option<String>,
    pub faction_ocl: Vec<FactionOCLInfo>,
    pub is_create_at_edge: Bool,
    pub is_faction_triggered: Bool,
}

impl Default for OCLUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            min_delay: 0,
            max_delay: 0,
            ocl: None,
            faction_ocl: Vec::new(),
            is_create_at_edge: false,
            is_faction_triggered: false,
        }
    }
}

impl ModuleData for OCLUpdateModuleData {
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

impl OCLUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, OCL_UPDATE_FIELDS)
    }
}

#[inline]
fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_ocl(
    _ini: &mut INI,
    data: &mut OCLUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = required_value(tokens)?;
    data.ocl = (!value.eq_ignore_ascii_case("NONE")).then(|| value.to_string());
    Ok(())
}

fn parse_faction_ocl(
    _ini: &mut INI,
    data: &mut OCLUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut parts: Vec<&str> = Vec::new();
    for token in tokens.iter().copied() {
        if token.is_empty() || token == "=" {
            continue;
        }
        for part in token.split(':') {
            if !part.is_empty() {
                parts.push(part);
            }
        }
    }

    let mut faction_name: Option<String> = None;
    let mut ocl_name: Option<String> = None;
    let mut i = 0;
    while i < parts.len() {
        let key = parts[i];
        if key.eq_ignore_ascii_case("Faction") {
            i += 1;
            if i >= parts.len() {
                return Err(INIError::InvalidData);
            }
            faction_name = Some(parts[i].to_string());
        } else if key.eq_ignore_ascii_case("OCL") {
            i += 1;
            if i >= parts.len() {
                return Err(INIError::InvalidData);
            }
            let raw = parts[i];
            ocl_name = (!raw.eq_ignore_ascii_case("NONE")).then(|| raw.to_string());
        }
        i += 1;
    }

    let faction_name = faction_name.ok_or(INIError::InvalidData)?;
    data.faction_ocl.push(FactionOCLInfo {
        faction_name,
        ocl: ocl_name,
    });
    Ok(())
}

fn parse_min_delay(
    _ini: &mut INI,
    data: &mut OCLUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.min_delay = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_max_delay(
    _ini: &mut INI,
    data: &mut OCLUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.max_delay = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_create_at_edge(
    _ini: &mut INI,
    data: &mut OCLUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.is_create_at_edge = INI::parse_bool(token)?;
    Ok(())
}

fn parse_faction_triggered(
    _ini: &mut INI,
    data: &mut OCLUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.is_faction_triggered = INI::parse_bool(token)?;
    Ok(())
}

const OCL_UPDATE_FIELDS: &[FieldParse<OCLUpdateModuleData>] = &[
    FieldParse {
        token: "OCL",
        parse: parse_ocl,
    },
    FieldParse {
        token: "FactionOCL",
        parse: parse_faction_ocl,
    },
    FieldParse {
        token: "MinDelay",
        parse: parse_min_delay,
    },
    FieldParse {
        token: "MaxDelay",
        parse: parse_max_delay,
    },
    FieldParse {
        token: "CreateAtEdge",
        parse: parse_create_at_edge,
    },
    FieldParse {
        token: "FactionTriggered",
        parse: parse_faction_triggered,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ocl_stores_authored_name_and_maps_none() {
        let mut data = OCLUpdateModuleData::default();
        let mut ini = INI::new();

        parse_ocl(&mut ini, &mut data, &["=", "OCL_DropSupply"]).expect("parse_ocl");
        assert_eq!(data.ocl.as_deref(), Some("OCL_DropSupply"));

        parse_ocl(&mut ini, &mut data, &["none"]).expect("parse_ocl none");
        assert!(data.ocl.is_none());
    }

    #[test]
    fn parse_faction_ocl_stores_authored_name_and_maps_none() {
        let mut data = OCLUpdateModuleData::default();
        let mut ini = INI::new();

        parse_faction_ocl(&mut ini, &mut data, &["Faction:America", "OCL:OCL_Drop"])
            .expect("parse_faction_ocl");
        parse_faction_ocl(&mut ini, &mut data, &["Faction:China", "OCL:NONE"])
            .expect("parse_faction_ocl none");
        assert_eq!(data.faction_ocl.len(), 2);
        assert_eq!(data.faction_ocl[0].faction_name, "America");
        assert_eq!(data.faction_ocl[0].ocl.as_deref(), Some("OCL_Drop"));
        assert_eq!(data.faction_ocl[1].faction_name, "China");
        assert!(data.faction_ocl[1].ocl.is_none());
    }
}
