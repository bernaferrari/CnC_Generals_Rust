//! Authored module data for `FireWeaponUpdate`.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::UnsignedInt;

/// Module data for FireWeaponUpdate.
#[derive(Clone, Debug, Default)]
pub struct FireWeaponUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Weapon template to fire
    pub weapon_template_name: String,

    /// Initial delay before first shot (in frames)
    pub initial_delay_frames: UnsignedInt,

    /// If non-zero, any other weapon having fired this recently will keep us from doing anything
    pub exclusive_weapon_delay: UnsignedInt,
}

impl ModuleData for FireWeaponUpdateModuleData {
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

impl FireWeaponUpdateModuleData {
    /// Parse module data from INI.
    /// Matches C++ FireWeaponUpdateModuleData::buildFieldParse().
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, FIRE_WEAPON_UPDATE_FIELDS)
    }

    /// Get weapon template name.
    /// Matches C++ m_weaponTemplate access pattern.
    pub fn weapon_template(&self) -> &str {
        &self.weapon_template_name
    }
}

fn parse_weapon_template(
    _ini: &mut INI,
    data: &mut FireWeaponUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.weapon_template_name = first_value_token(tokens)?.to_string();
    Ok(())
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_initial_delay(
    _ini: &mut INI,
    data: &mut FireWeaponUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.initial_delay_frames = INI::parse_duration_unsigned_int(first_value_token(tokens)?)?;
    Ok(())
}

fn parse_exclusive_weapon_delay(
    _ini: &mut INI,
    data: &mut FireWeaponUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.exclusive_weapon_delay = INI::parse_duration_unsigned_int(first_value_token(tokens)?)?;
    Ok(())
}

pub const FIRE_WEAPON_UPDATE_FIELDS: &[FieldParse<FireWeaponUpdateModuleData>] = &[
    FieldParse {
        token: "Weapon",
        parse: parse_weapon_template,
    },
    FieldParse {
        token: "InitialDelay",
        parse: parse_initial_delay,
    },
    FieldParse {
        token: "ExclusiveWeaponDelay",
        parse: parse_exclusive_weapon_delay,
    },
];
