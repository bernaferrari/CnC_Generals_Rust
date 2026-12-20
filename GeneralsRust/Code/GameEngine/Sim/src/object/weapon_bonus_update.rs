//! Authored module data for `WeaponBonusUpdate`.

use crate::kind_of::classic::parse_kind_of_mask;
use crate::weapon::WeaponBonusConditionType;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Real, UnsignedInt};

/// Module data for `WeaponBonusUpdate`.
/// Matches C++ `WeaponBonusUpdateModuleData` fields from `WeaponBonusUpdate.h`.
#[derive(Clone, Debug)]
pub struct WeaponBonusUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub required_affect_kind_of: u128,
    pub forbidden_affect_kind_of: u128,
    pub bonus_duration: UnsignedInt,
    pub bonus_delay: UnsignedInt,
    pub bonus_range: Real,
    pub bonus_condition_type: Option<WeaponBonusConditionType>,
}

impl Default for WeaponBonusUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            required_affect_kind_of: 0,
            forbidden_affect_kind_of: 0,
            bonus_duration: 0,
            bonus_delay: 0,
            bonus_range: 0.0,
            bonus_condition_type: None,
        }
    }
}

impl ModuleData for WeaponBonusUpdateModuleData {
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

impl WeaponBonusUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, WEAPON_BONUS_UPDATE_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    INI::parse_duration_unsigned_int(required_value(tokens)?)
}

fn parse_bonus_condition(token: &str) -> Result<WeaponBonusConditionType, INIError> {
    let idx = INI::parse_index_list(token, WEAPON_BONUS_NAMES)?;
    WEAPON_BONUS_TYPES
        .get(idx)
        .copied()
        .ok_or(INIError::InvalidData)
}

fn parse_required_affect_kind_of(
    _ini: &mut INI,
    data: &mut WeaponBonusUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.required_affect_kind_of = parse_kind_of_mask(tokens);
    Ok(())
}

fn parse_forbidden_affect_kind_of(
    _ini: &mut INI,
    data: &mut WeaponBonusUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.forbidden_affect_kind_of = parse_kind_of_mask(tokens);
    Ok(())
}

fn parse_bonus_duration(
    _ini: &mut INI,
    data: &mut WeaponBonusUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.bonus_duration = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_bonus_delay(
    _ini: &mut INI,
    data: &mut WeaponBonusUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.bonus_delay = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_bonus_range(
    _ini: &mut INI,
    data: &mut WeaponBonusUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.bonus_range = INI::parse_real(token)?;
    Ok(())
}

fn parse_bonus_condition_type(
    _ini: &mut INI,
    data: &mut WeaponBonusUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.bonus_condition_type = Some(parse_bonus_condition(required_value(tokens)?)?);
    Ok(())
}

const WEAPON_BONUS_UPDATE_FIELDS: &[FieldParse<WeaponBonusUpdateModuleData>] = &[
    FieldParse {
        token: "RequiredAffectKindOf",
        parse: parse_required_affect_kind_of,
    },
    FieldParse {
        token: "ForbiddenAffectKindOf",
        parse: parse_forbidden_affect_kind_of,
    },
    FieldParse {
        token: "BonusDuration",
        parse: parse_bonus_duration,
    },
    FieldParse {
        token: "BonusDelay",
        parse: parse_bonus_delay,
    },
    FieldParse {
        token: "BonusRange",
        parse: parse_bonus_range,
    },
    FieldParse {
        token: "BonusConditionType",
        parse: parse_bonus_condition_type,
    },
];

const WEAPON_BONUS_TYPES: &[WeaponBonusConditionType] = &[
    WeaponBonusConditionType::Garrisoned,
    WeaponBonusConditionType::Horde,
    WeaponBonusConditionType::ContinuousFireMean,
    WeaponBonusConditionType::ContinuousFireFast,
    WeaponBonusConditionType::Nationalism,
    WeaponBonusConditionType::PlayerUpgrade,
    WeaponBonusConditionType::DroneSpotting,
    WeaponBonusConditionType::Demoralized,
    WeaponBonusConditionType::Enthusiastic,
    WeaponBonusConditionType::Veteran,
    WeaponBonusConditionType::Elite,
    WeaponBonusConditionType::Hero,
    WeaponBonusConditionType::BattleplanBombardment,
    WeaponBonusConditionType::BattleplanHoldtheLine,
    WeaponBonusConditionType::BattleplanSearchAndDestroy,
    WeaponBonusConditionType::Subliminal,
    WeaponBonusConditionType::SoloHumanEasy,
    WeaponBonusConditionType::SoloHumanNormal,
    WeaponBonusConditionType::SoloHumanHard,
    WeaponBonusConditionType::SoloAiEasy,
    WeaponBonusConditionType::SoloAiNormal,
    WeaponBonusConditionType::SoloAiHard,
    WeaponBonusConditionType::TargetFaerieFire,
    WeaponBonusConditionType::Fanaticism,
    WeaponBonusConditionType::FrenzyOne,
    WeaponBonusConditionType::FrenzyTwo,
    WeaponBonusConditionType::FrenzyThree,
];

const WEAPON_BONUS_NAMES: &[&str] = &[
    "GARRISONED",
    "HORDE",
    "CONTINUOUS_FIRE_MEAN",
    "CONTINUOUS_FIRE_FAST",
    "NATIONALISM",
    "PLAYER_UPGRADE",
    "DRONE_SPOTTING",
    "DEMORALIZED_OBSOLETE",
    "ENTHUSIASTIC",
    "VETERAN",
    "ELITE",
    "HERO",
    "BATTLEPLAN_BOMBARDMENT",
    "BATTLEPLAN_HOLDTHELINE",
    "BATTLEPLAN_SEARCHANDDESTROY",
    "SUBLIMINAL",
    "SOLO_HUMAN_EASY",
    "SOLO_HUMAN_NORMAL",
    "SOLO_HUMAN_HARD",
    "SOLO_AI_EASY",
    "SOLO_AI_NORMAL",
    "SOLO_AI_HARD",
    "TARGET_FAERIE_FIRE",
    "FANATICISM",
    "FRENZY_ONE",
    "FRENZY_TWO",
    "FRENZY_THREE",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_bonus_fields_use_cpp_ini_token_handling() {
        let mut data = WeaponBonusUpdateModuleData::default();
        let mut ini = INI::new();

        parse_bonus_duration(&mut ini, &mut data, &["=", "1500ms"]).expect("duration");
        parse_bonus_delay(&mut ini, &mut data, &["=", "1500ms"]).expect("delay");
        parse_bonus_range(&mut ini, &mut data, &["=", "125.5f"]).expect("range");
        parse_bonus_condition_type(&mut ini, &mut data, &["=", "FRENZY_TWO"]).expect("condition");

        assert_eq!(data.bonus_duration, 45);
        assert_eq!(data.bonus_delay, 45);
        assert!((data.bonus_range - 125.5).abs() < f32::EPSILON);
        assert_eq!(
            data.bonus_condition_type,
            Some(WeaponBonusConditionType::FrenzyTwo)
        );
    }

    #[test]
    fn weapon_bonus_condition_rejects_unknown_tokens_like_cpp_parse_index_list() {
        let mut data = WeaponBonusUpdateModuleData::default();
        let mut ini = INI::new();

        let err = parse_bonus_condition_type(&mut ini, &mut data, &["NOT_A_BONUS"])
            .expect_err("invalid bonus condition");

        assert!(matches!(err, INIError::InvalidData));
        assert_eq!(data.bonus_condition_type, None);
    }
}
