//! Authored module data for LeafletDropBehavior.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored timing/radius/FX fields for LeafletDropBehavior.
#[derive(Clone, Debug)]
pub struct LeafletDropBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub delay_frames: u32,
    pub disabled_duration: u32,
    pub radius: f32,
    pub leaflet_fx_particle_system: Option<AsciiString>,
}

impl Default for LeafletDropBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            delay_frames: 1,
            disabled_duration: 0,
            radius: 60.0,
            leaflet_fx_particle_system: None,
        }
    }
}

impl ModuleData for LeafletDropBehaviorModuleData {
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

impl LeafletDropBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, LEAFLET_DROP_BEHAVIOR_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

pub const LEAFLET_DROP_BEHAVIOR_FIELDS: &[FieldParse<LeafletDropBehaviorModuleData>] = &[
    FieldParse {
        token: "Delay",
        parse: |_ini, data, tokens| {
            data.delay_frames = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DisabledDuration",
        parse: |_ini, data, tokens| {
            data.disabled_duration = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "AffectRadius",
        parse: |_ini, data, tokens| {
            data.radius = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "LeafletFXParticleSystem",
        parse: |_ini, data, tokens| {
            let token = required_value(tokens)?;
            if token.eq_ignore_ascii_case("NONE") {
                data.leaflet_fx_particle_system = None;
            } else {
                data.leaflet_fx_particle_system = Some(AsciiString::from(token));
            }
            Ok(())
        },
    },
];
