//! Authored module data for `StickyBombUpdate`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;
use generals_game_domain::primitives::Real;

#[derive(Clone, Debug)]
pub struct StickyBombUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub attach_to_bone: AsciiString,
    pub offset_z: Real,
    /// Authored `GeometryBasedDamageWeapon` name, retained even when no
    /// WeaponStore is bound at parse so the receiving world can rebind it.
    pub geometry_based_damage_weapon_name: Option<String>,
    /// Authored `GeometryBasedDamageFX` name (`NONE` maps to `None`).
    pub geometry_based_damage_fx: Option<String>,
}

impl Default for StickyBombUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            attach_to_bone: AsciiString::new(),
            offset_z: 10.0,
            geometry_based_damage_weapon_name: None,
            geometry_based_damage_fx: None,
        }
    }
}

impl_module_data!(StickyBombUpdateModuleData);

impl StickyBombUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, STICKY_BOMB_UPDATE_FIELDS)
    }
}

use crate::object::ini_parse::first_non_eq_token as required_value;

pub fn parse_attach_to_bone(
    _ini: &mut INI,
    data: &mut StickyBombUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.attach_to_bone = AsciiString::from(INI::parse_ascii_string(token)?.as_str());
    Ok(())
}

pub fn parse_offset_z(
    _ini: &mut INI,
    data: &mut StickyBombUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.offset_z = INI::parse_real(token)?;
    Ok(())
}

pub fn parse_geometry_based_damage_weapon(
    _ini: &mut INI,
    data: &mut StickyBombUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.geometry_based_damage_weapon_name =
        (!token.eq_ignore_ascii_case("NONE")).then(|| token.to_string());
    Ok(())
}

pub fn parse_geometry_based_damage_fx(
    _ini: &mut INI,
    data: &mut StickyBombUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.geometry_based_damage_fx =
        (!token.eq_ignore_ascii_case("NONE")).then(|| token.to_string());
    Ok(())
}

const STICKY_BOMB_UPDATE_FIELDS: &[FieldParse<StickyBombUpdateModuleData>] = &[
    FieldParse {
        token: "AttachToTargetBone",
        parse: parse_attach_to_bone,
    },
    FieldParse {
        token: "OffsetZ",
        parse: parse_offset_z,
    },
    FieldParse {
        token: "GeometryBasedDamageWeapon",
        parse: parse_geometry_based_damage_weapon,
    },
    FieldParse {
        token: "GeometryBasedDamageFX",
        parse: parse_geometry_based_damage_fx,
    },
];
