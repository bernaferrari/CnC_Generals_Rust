////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! FILE: ini_object.rs
//! Author: Colin Day, November 2001 (Converted to Rust)
//! Desc:   Parsing Object INI entries

use crate::common::ascii_string::AsciiString;
use crate::common::ini::ini::{INI, INIError, INIResult};
use crate::common::thing::thing_factory::{
    ThingFactory as RuntimeThingFactory, get_thing_factory, init_thing_factory,
};
use crate::common::thing::thing_template::{
    WeaponSetDefinition, parse_bool_field, parse_u32_field, split_weapon_condition_tokens,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::RwLock;

/// Result type for object parsing operations
pub type ObjectParseResult<T> = Result<T, ObjectParseError>;

/// Errors that can occur during object parsing
#[derive(Debug, Clone, PartialEq)]
pub enum ObjectParseError {
    InvalidObjectName,
    MissingReskinSource,
    ThingFactoryError(String),
    ParsingError(String),
}

impl std::fmt::Display for ObjectParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ObjectParseError::InvalidObjectName => write!(f, "Invalid object name"),
            ObjectParseError::MissingReskinSource => write!(f, "Missing reskin source"),
            ObjectParseError::ThingFactoryError(msg) => write!(f, "Thing factory error: {}", msg),
            ObjectParseError::ParsingError(msg) => write!(f, "Parsing error: {}", msg),
        }
    }
}

impl std::error::Error for ObjectParseError {}

/// Object definition data
#[derive(Debug, Clone)]
pub struct ObjectDefinition {
    pub name: AsciiString,
    pub reskin_from: Option<AsciiString>,
    pub properties: HashMap<String, String>,
}

impl ObjectDefinition {
    pub fn new(name: AsciiString) -> Self {
        Self {
            name,
            reskin_from: None,
            properties: HashMap::new(),
        }
    }

    pub fn new_with_reskin(name: AsciiString, reskin_from: AsciiString) -> Self {
        Self {
            name,
            reskin_from: Some(reskin_from),
            properties: HashMap::new(),
        }
    }

    pub fn add_property(&mut self, key: String, value: String) {
        self.properties.insert(key, value);
    }

}

/// Object-definition helper bridge for parsing and lookup.
pub struct ThingFactory;

fn with_runtime_factory<F, T>(operation: F) -> ObjectParseResult<T>
where
    F: FnOnce(&mut RuntimeThingFactory) -> Result<T, String>,
{
    let needs_init = {
        let guard = get_thing_factory().map_err(|_| {
            ObjectParseError::ThingFactoryError("Failed to lock thing factory".to_string())
        })?;
        guard.is_none()
    };
    if needs_init {
        init_thing_factory()
            .map_err(|err| ObjectParseError::ThingFactoryError(format!("Init failed: {}", err)))?;
    }

    let mut guard = get_thing_factory().map_err(|_| {
        ObjectParseError::ThingFactoryError("Failed to lock thing factory".to_string())
    })?;
    let factory = guard.as_mut().ok_or_else(|| {
        ObjectParseError::ThingFactoryError("Thing factory unavailable after init".to_string())
    })?;
    operation(factory).map_err(ObjectParseError::ThingFactoryError)
}

impl ThingFactory {
    /// Parse object definition - equivalent to ThingFactory::parseObjectDefinition
    pub fn parse_object_definition(
        name: AsciiString,
        reskin_from: Option<AsciiString>,
    ) -> ObjectParseResult<ObjectDefinition> {
        // Validate object name
        if name.is_empty() {
            return Err(ObjectParseError::InvalidObjectName);
        }

        // Create object definition
        let object_def = if let Some(reskin_source) = reskin_from {
            if reskin_source.is_empty() {
                ObjectDefinition::new(name.clone())
            } else {
                ObjectDefinition::new_with_reskin(name.clone(), reskin_source)
            }
        } else {
            ObjectDefinition::new(name.clone())
        };

        Ok(object_def)
    }

    /// Register an object definition with the factory
    pub fn register_object_definition(definition: ObjectDefinition) -> ObjectParseResult<()> {
        let services = crate::common::common_services::common_services();
        services
            .ini
            .world_defs
            .write()
            .object_definitions
            .insert(definition.name.as_str().to_ascii_lowercase(), definition);
        Ok(())
    }

}

/// INI parsing functions for objects
pub struct IniObject;

impl IniObject {
    /// Parse Object entry from an INI line - equivalent to INI::parseObjectDefinition.
    pub fn parse_object_definition_from_ini(ini: &mut INI) -> INIResult<()> {
        let tokens = ini.get_line_tokens();
        let name = tokens
            .iter()
            .skip(1)
            .find(|token| **token != "=")
            .ok_or(INIError::InvalidData)?
            .to_string();

        with_runtime_factory(|factory| factory.parse_object_definition(ini, &name, ""))
            .map_err(|_| INIError::InvalidData)
    }

    /// Parse ObjectReskin entry from an INI line - equivalent to INI::parseObjectReskinDefinition.
    pub fn parse_object_reskin_definition_from_ini(ini: &mut INI) -> INIResult<()> {
        let tokens = ini.get_line_tokens();
        let mut args = tokens.iter().skip(1).filter(|token| **token != "=");
        let name = args.next().ok_or(INIError::InvalidData)?.to_string();
        let reskin_from = args.next().ok_or(INIError::InvalidData)?.to_string();

        with_runtime_factory(|factory| factory.parse_object_definition(ini, &name, &reskin_from))
            .map_err(|_| INIError::InvalidData)
    }

    /// Parse Object entry - equivalent to INI::parseObjectDefinition
    pub fn parse_object_definition(name: AsciiString) -> ObjectParseResult<()> {
        let empty_string = AsciiString::from("");
        let object_def = ThingFactory::parse_object_definition(name, Some(empty_string))?;
        ThingFactory::register_object_definition(object_def)?;
        Ok(())
    }

    /// Parse a complete object block from INI data
    pub fn parse_object_block(
        name: AsciiString,
        reskin_from: Option<AsciiString>,
        properties: HashMap<String, String>,
    ) -> ObjectParseResult<ObjectDefinition> {
        let mut object_def = ThingFactory::parse_object_definition(name, reskin_from)?;

        // Add all properties from the INI block
        for (key, value) in properties {
            object_def.add_property(key, value);
        }

        Ok(object_def)
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::bit_flags::WeaponSetFlags;
    use crate::common::thing::thing_template::WeaponTemplateSet;

}
