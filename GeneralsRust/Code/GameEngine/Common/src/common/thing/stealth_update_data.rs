//! Authored StealthUpdate module data from StealthUpdate.cpp.

use super::module::{ModuleData, NameKeyType};
use crate::common::ini::{FieldParse, INI, INIError};
use crate::common::system::{Snapshotable, Xfer};
use generals_game_domain::object_status::parse_object_status_bits;
use generals_game_domain::stealth::{StealthForbiddenConditions, StealthUpdateData};

#[derive(Debug, Clone, Default)]
pub struct StealthUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub tuning: StealthUpdateData,
    pub disguise_fx: Option<String>,
    pub disguise_reveal_fx: Option<String>,
    pub enemy_detection_eva_event: Option<String>,
    pub own_detection_eva_event: Option<String>,
}

impl StealthUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, STEALTH_UPDATE_FIELDS)
    }

    pub fn set_hint_detectable_states_from_tokens(
        &mut self,
        tokens: &[&str],
    ) -> Result<(), String> {
        self.tuning.hint_detectable_status = parse_status_tokens(tokens)?;
        Ok(())
    }

    pub fn authored_presentation_names(
        &self,
    ) -> (Option<&str>, Option<&str>, Option<&str>, Option<&str>) {
        (
            self.disguise_fx.as_deref(),
            self.disguise_reveal_fx.as_deref(),
            self.enemy_detection_eva_event.as_deref(),
            self.own_detection_eva_event.as_deref(),
        )
    }

    pub fn set_required_status_from_tokens(&mut self, tokens: &[&str]) -> Result<(), String> {
        self.tuning.required_status = parse_status_tokens(tokens)?;
        Ok(())
    }

    pub fn set_forbidden_status_from_tokens(&mut self, tokens: &[&str]) -> Result<(), String> {
        self.tuning.forbidden_status = parse_status_tokens(tokens)?;
        Ok(())
    }
}

impl ModuleData for StealthUpdateModuleData {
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

impl Snapshotable for StealthUpdateModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

fn parse_status_tokens(tokens: &[&str]) -> Result<u64, String> {
    let normalized: Vec<&str> = tokens
        .iter()
        .copied()
        .filter(|token| *token != "=")
        .collect();
    if normalized.len() > 1
        && normalized
            .iter()
            .any(|token| token.eq_ignore_ascii_case("NONE"))
    {
        return Err("mixing NONE with other tokens is invalid".to_string());
    }
    parse_object_status_bits(normalized)
}

fn parse_to_string(tokens: &[&str]) -> Option<String> {
    let combined = tokens
        .iter()
        .copied()
        .filter(|token| *token != "=")
        .collect::<Vec<&str>>();
    if combined.is_empty() {
        None
    } else {
        Some(combined.join(" "))
    }
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_hint_detectable_conditions(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.set_hint_detectable_states_from_tokens(tokens)
        .map_err(|_| INIError::InvalidData)
}

fn parse_required_status(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.set_required_status_from_tokens(tokens)
        .map_err(|_| INIError::InvalidData)
}

fn parse_forbidden_status(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.set_forbidden_status_from_tokens(tokens)
        .map_err(|_| INIError::InvalidData)
}

fn parse_duration_field(field: &mut u32, tokens: &[&str]) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    *field = INI::parse_duration_unsigned_int(value)?;
    Ok(())
}

fn parse_real_field(field: &mut f32, tokens: &[&str]) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    *field = INI::parse_real(value)?;
    Ok(())
}

fn parse_percent_field(field: &mut f32, tokens: &[&str]) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    *field = INI::parse_percent_to_real(value)?;
    Ok(())
}

fn parse_bool_field(field: &mut bool, tokens: &[&str]) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    *field = INI::parse_bool(value)?;
    Ok(())
}

fn parse_fx_field(field: &mut Option<String>, tokens: &[&str]) -> Result<(), INIError> {
    *field = parse_to_string(tokens);
    Ok(())
}

fn parse_eva_field(field: &mut Option<String>, tokens: &[&str]) -> Result<(), INIError> {
    *field = parse_to_string(tokens);
    Ok(())
}

fn parse_stealth_level_conditions(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut mask = 0u32;
    for token in tokens.iter().copied().filter(|token| *token != "=") {
        if let Ok(bits) = INI::parse_unsigned_int(token) {
            mask |= bits;
            continue;
        }

        if let Some(flag) = StealthForbiddenConditions::parse(token.trim().trim_start_matches('+'))
        {
            mask |= flag.bits();
        }
    }
    data.tuning.forbidden_conditions = StealthForbiddenConditions::from_bits(mask);
    Ok(())
}

fn parse_move_threshold_speed(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.tuning.move_threshold_speed = INI::parse_velocity_real(value)?;
    Ok(())
}

fn parse_reveal_distance(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_real_field(&mut data.tuning.reveal_distance_from_target, tokens)
}

fn parse_disguise_transition_time(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_duration_field(&mut data.tuning.disguise_transition_frames, tokens)
}

fn parse_disguise_reveal_transition_time(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_duration_field(&mut data.tuning.disguise_reveal_transition_frames, tokens)
}

fn parse_stealth_delay(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_duration_field(&mut data.tuning.stealth_delay_frames, tokens)
}

fn parse_pulse_frequency(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_duration_field(&mut data.tuning.pulse_frames, tokens)
}

fn parse_black_market_delay(
    _ini: &mut INI,
    data: &mut StealthUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_duration_field(&mut data.tuning.black_market_check_frames, tokens)
}

const STEALTH_UPDATE_FIELDS: &[FieldParse<StealthUpdateModuleData>] = &[
    FieldParse {
        token: "StealthDelay",
        parse: parse_stealth_delay,
    },
    FieldParse {
        token: "MoveThresholdSpeed",
        parse: parse_move_threshold_speed,
    },
    FieldParse {
        token: "StealthForbiddenConditions",
        parse: parse_stealth_level_conditions,
    },
    FieldParse {
        token: "HintDetectableConditions",
        parse: parse_hint_detectable_conditions,
    },
    FieldParse {
        token: "RequiredStatus",
        parse: parse_required_status,
    },
    FieldParse {
        token: "ForbiddenStatus",
        parse: parse_forbidden_status,
    },
    FieldParse {
        token: "FriendlyOpacityMin",
        parse: |_, data, tokens| parse_percent_field(&mut data.tuning.friendly_opacity_min, tokens),
    },
    FieldParse {
        token: "FriendlyOpacityMax",
        parse: |_, data, tokens| parse_percent_field(&mut data.tuning.friendly_opacity_max, tokens),
    },
    FieldParse {
        token: "PulseFrequency",
        parse: parse_pulse_frequency,
    },
    FieldParse {
        token: "DisguisesAsTeam",
        parse: |_, data, tokens| parse_bool_field(&mut data.tuning.disguises_as_team, tokens),
    },
    FieldParse {
        token: "RevealDistanceFromTarget",
        parse: parse_reveal_distance,
    },
    FieldParse {
        token: "OrderIdleEnemiesToAttackMeUponReveal",
        parse: |_, data, tokens| {
            parse_bool_field(
                &mut data.tuning.order_idle_enemies_to_attack_me_upon_reveal,
                tokens,
            )
        },
    },
    FieldParse {
        token: "DisguiseFX",
        parse: |_, data, tokens| parse_fx_field(&mut data.disguise_fx, tokens),
    },
    FieldParse {
        token: "DisguiseRevealFX",
        parse: |_, data, tokens| parse_fx_field(&mut data.disguise_reveal_fx, tokens),
    },
    FieldParse {
        token: "DisguiseTransitionTime",
        parse: parse_disguise_transition_time,
    },
    FieldParse {
        token: "DisguiseRevealTransitionTime",
        parse: parse_disguise_reveal_transition_time,
    },
    FieldParse {
        token: "InnateStealth",
        parse: |_, data, tokens| parse_bool_field(&mut data.tuning.innate_stealth, tokens),
    },
    FieldParse {
        token: "UseRiderStealth",
        parse: |_, data, tokens| parse_bool_field(&mut data.tuning.use_rider_stealth, tokens),
    },
    FieldParse {
        token: "EnemyDetectionEvaEvent",
        parse: |_, data, tokens| parse_eva_field(&mut data.enemy_detection_eva_event, tokens),
    },
    FieldParse {
        token: "OwnDetectionEvaEvent",
        parse: |_, data, tokens| parse_eva_field(&mut data.own_detection_eva_event, tokens),
    },
    FieldParse {
        token: "BlackMarketCheckDelay",
        parse: parse_black_market_delay,
    },
    FieldParse {
        token: "GrantedBySpecialPower",
        parse: |_, data, tokens| {
            parse_bool_field(&mut data.tuning.granted_by_special_power, tokens)
        },
    },
];
