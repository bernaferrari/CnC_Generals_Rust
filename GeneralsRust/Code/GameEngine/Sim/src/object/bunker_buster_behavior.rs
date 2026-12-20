//! Authored module data for `BunkerBusterBehavior`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Real, UnsignedInt};
use std::any::Any;

/// Module data for bunker buster behavior.
#[derive(Clone, Debug)]
pub struct BunkerBusterBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Upgrade required for bunker buster to be active (optional).
    pub upgrade_required: Option<AsciiString>,
    /// Authored FX name to play on detonation.
    pub detonation_fx: Option<String>,
    /// Authored FX name to play while crashing through bunker.
    pub crash_through_bunker_fx: Option<String>,
    /// Frequency (in frames) for crash FX.
    pub crash_through_bunker_fx_frequency: UnsignedInt,
    /// Radius of seismic effect.
    pub seismic_effect_radius: Real,
    /// Magnitude of seismic effect.
    pub seismic_effect_magnitude: Real,
    /// Authored shockwave weapon template name.
    pub shockwave_weapon_template: Option<String>,
    /// Authored occupant damage weapon template name.
    pub occupant_damage_weapon_template: Option<String>,
}

impl Default for BunkerBusterBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            upgrade_required: None,
            detonation_fx: None,
            crash_through_bunker_fx: None,
            crash_through_bunker_fx_frequency: 4,
            seismic_effect_radius: 140.0,
            seismic_effect_magnitude: 6.0,
            shockwave_weapon_template: None,
            occupant_damage_weapon_template: None,
        }
    }
}

impl ModuleData for BunkerBusterBehaviorModuleData {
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

#[inline]
fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_ascii_string_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(AsciiString),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(AsciiString::from(value));
    Ok(())
}

fn parse_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_real(value)?);
    Ok(())
}

fn parse_duration_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_duration_unsigned_int(value)?);
    Ok(())
}

fn parse_name_option_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Option<String>),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter((!value.eq_ignore_ascii_case("NONE")).then(|| value.to_string()));
    Ok(())
}

const BUNKER_BUSTER_FIELDS: &[FieldParse<BunkerBusterBehaviorModuleData>] = &[
    FieldParse {
        token: "UpgradeRequired",
        parse: |ini, data, tokens| {
            parse_ascii_string_field(ini, &mut |v| data.upgrade_required = Some(v), tokens)
        },
    },
    FieldParse {
        token: "DetonationFX",
        parse: |ini, data, tokens| {
            parse_name_option_field(ini, &mut |v| data.detonation_fx = v, tokens)
        },
    },
    FieldParse {
        token: "CrashThroughBunkerFX",
        parse: |ini, data, tokens| {
            parse_name_option_field(ini, &mut |v| data.crash_through_bunker_fx = v, tokens)
        },
    },
    FieldParse {
        token: "CrashThroughBunkerFXFrequency",
        parse: |ini, data, tokens| {
            parse_duration_field(
                ini,
                &mut |v| data.crash_through_bunker_fx_frequency = v,
                tokens,
            )
        },
    },
    FieldParse {
        token: "SeismicEffectRadius",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.seismic_effect_radius = v, tokens)
        },
    },
    FieldParse {
        token: "SeismicEffectMagnitude",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.seismic_effect_magnitude = v, tokens)
        },
    },
    FieldParse {
        token: "ShockwaveWeaponTemplate",
        parse: |ini, data, tokens| {
            parse_name_option_field(ini, &mut |v| data.shockwave_weapon_template = v, tokens)
        },
    },
    FieldParse {
        token: "OccupantDamageWeaponTemplate",
        parse: |ini, data, tokens| {
            parse_name_option_field(
                ini,
                &mut |v| data.occupant_damage_weapon_template = v,
                tokens,
            )
        },
    },
];

impl BunkerBusterBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, BUNKER_BUSTER_FIELDS)
    }
}
