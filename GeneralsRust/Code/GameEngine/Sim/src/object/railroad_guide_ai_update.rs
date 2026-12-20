//! Authored module data for `RailroadBehavior`.

use crate::physics_definition::{PhysicsBehaviorModuleData, physics_ini_gravity};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Real, UnsignedInt};

/// INI-configurable module data for `RailroadBehavior`, embedding `PhysicsBehaviorModuleData`.
#[derive(Debug, Clone)]
pub struct RailroadBehaviorModuleData {
    pub base: PhysicsBehaviorModuleData,
    pub carriage_template_names: Vec<AsciiString>,
    pub path_prefix_name: AsciiString,
    pub crash_fx_template_name: AsciiString,
    pub is_locomotive: Bool,
    pub running_garrison_speed_max: Real,
    pub kill_speed_min: Real,
    pub speed_max: Real,
    pub acceleration: Real,
    pub braking: Real,
    pub friction: Real,
    pub wait_at_station_time: UnsignedInt,
    pub running_sound: String,
    pub clickety_clack_sound: String,
    pub whistle_sound: String,
    pub meaty_impact_default_sound: String,
    pub big_metal_impact_default_sound: String,
    pub small_metal_impact_default_sound: String,
}

impl Default for RailroadBehaviorModuleData {
    fn default() -> Self {
        Self {
            base: PhysicsBehaviorModuleData::default(),
            carriage_template_names: Vec::new(),
            path_prefix_name: AsciiString::new(),
            crash_fx_template_name: AsciiString::new(),
            is_locomotive: false,
            running_garrison_speed_max: 1.0,
            kill_speed_min: 1.0,
            speed_max: 4.0,
            acceleration: 1.01,
            braking: 0.99,
            friction: 0.97,
            wait_at_station_time: 150,
            running_sound: String::new(),
            clickety_clack_sound: String::new(),
            whistle_sound: String::new(),
            meaty_impact_default_sound: String::new(),
            big_metal_impact_default_sound: String::new(),
            small_metal_impact_default_sound: String::new(),
        }
    }
}

impl ModuleData for RailroadBehaviorModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_audio_event(
    setter: &mut dyn FnMut(String),
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(token.to_string());
    Ok(())
}

fn parse_real_field(setter: &mut dyn FnMut(Real), tokens: &[&str]) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(INI::parse_real(token)?);
    Ok(())
}

fn parse_bool_field(setter: &mut dyn FnMut(Bool), tokens: &[&str]) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(INI::parse_bool(token)?);
    Ok(())
}

fn parse_duration_unsigned_field(
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(INI::parse_duration_unsigned_int(token)?);
    Ok(())
}

fn parse_carriage_list(
    _ini: &mut INI,
    data: &mut RailroadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values = value_tokens(tokens)?;
    data.carriage_template_names
        .extend(values.iter().map(|t| AsciiString::from(*t)));
    Ok(())
}

fn parse_ascii_field(setter: &mut dyn FnMut(AsciiString), tokens: &[&str]) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(AsciiString::from(token));
    Ok(())
}

fn value_tokens<'a>(tokens: &'a [&'a str]) -> Result<Vec<&'a str>, INIError> {
    let values: Vec<_> = tokens
        .iter()
        .copied()
        .filter(|token| *token != "=")
        .collect();
    if values.is_empty() {
        return Err(INIError::InvalidData);
    }
    Ok(values)
}

const RAILROAD_BEHAVIOR_FIELDS: &[FieldParse<RailroadBehaviorModuleData>] = &[
    FieldParse {
        token: "CarriageTemplateName",
        parse: parse_carriage_list,
    },
    FieldParse {
        token: "PathPrefixName",
        parse: |_, data, tokens| parse_ascii_field(&mut |v| data.path_prefix_name = v, tokens),
    },
    FieldParse {
        token: "CrashFXTemplateName",
        parse: |_, data, tokens| {
            parse_ascii_field(&mut |v| data.crash_fx_template_name = v, tokens)
        },
    },
    FieldParse {
        token: "IsLocomotive",
        parse: |_, data, tokens| parse_bool_field(&mut |v| data.is_locomotive = v, tokens),
    },
    FieldParse {
        token: "RunningGarrisonSpeedMax",
        parse: |_, data, tokens| {
            parse_real_field(&mut |v| data.running_garrison_speed_max = v, tokens)
        },
    },
    FieldParse {
        token: "KillSpeedMin",
        parse: |_, data, tokens| parse_real_field(&mut |v| data.kill_speed_min = v, tokens),
    },
    FieldParse {
        token: "SpeedMax",
        parse: |_, data, tokens| parse_real_field(&mut |v| data.speed_max = v, tokens),
    },
    FieldParse {
        token: "Acceleration",
        parse: |_, data, tokens| parse_real_field(&mut |v| data.acceleration = v, tokens),
    },
    FieldParse {
        token: "Braking",
        parse: |_, data, tokens| parse_real_field(&mut |v| data.braking = v, tokens),
    },
    FieldParse {
        token: "Friction",
        parse: |_, data, tokens| parse_real_field(&mut |v| data.friction = v, tokens),
    },
    FieldParse {
        token: "WaitAtStationTime",
        parse: |_, data, tokens| {
            parse_duration_unsigned_field(&mut |v| data.wait_at_station_time = v, tokens)
        },
    },
    FieldParse {
        token: "RunningSound",
        parse: |_, data, tokens| parse_audio_event(&mut |v| data.running_sound = v, tokens),
    },
    FieldParse {
        token: "ClicketyClackSound",
        parse: |_, data, tokens| parse_audio_event(&mut |v| data.clickety_clack_sound = v, tokens),
    },
    FieldParse {
        token: "WhistleSound",
        parse: |_, data, tokens| parse_audio_event(&mut |v| data.whistle_sound = v, tokens),
    },
    FieldParse {
        token: "MeatyBounceSound",
        parse: |_, data, tokens| {
            parse_audio_event(&mut |v| data.meaty_impact_default_sound = v, tokens)
        },
    },
    FieldParse {
        token: "BigMetalBounceSound",
        parse: |_, data, tokens| {
            parse_audio_event(&mut |v| data.big_metal_impact_default_sound = v, tokens)
        },
    },
    FieldParse {
        token: "SmallMetalBounceSound",
        parse: |_, data, tokens| {
            parse_audio_event(&mut |v| data.small_metal_impact_default_sound = v, tokens)
        },
    },
];

impl RailroadBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        // C++ RailroadGuideAIUpdate.h:28-56 adds PhysicsUpdate.cpp:140-173's
        // table before Railroad's fields in one MultiIniFieldParse. Both use
        // the same owned base value and consume this body's single End.
        ini.init_from_ini_with_fields_intercept(
            self,
            RAILROAD_BEHAVIOR_FIELDS,
            |_, data, field, tokens| {
                data.base
                    .definition
                    .parse_ini_tokens(field, tokens, physics_ini_gravity)
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_field(data: &mut RailroadBehaviorModuleData, token: &str, values: &[&str]) {
        let field = RAILROAD_BEHAVIOR_FIELDS
            .iter()
            .find(|field| field.token == token)
            .expect("field exists");
        let mut ini = INI::new();
        (field.parse)(&mut ini, data, values).expect("field parses");
    }

    #[test]
    fn railroad_behavior_fields_accept_ini_equals_token() {
        let mut data = RailroadBehaviorModuleData::default();

        parse_field(
            &mut data,
            "CarriageTemplateName",
            &["=", "TrainCarA", "TrainCarB"],
        );
        parse_field(&mut data, "PathPrefixName", &["=", "TrainPath"]);
        parse_field(&mut data, "CrashFXTemplateName", &["=", "TrainCrashFX"]);
        parse_field(&mut data, "IsLocomotive", &["=", "Yes"]);
        parse_field(&mut data, "RunningGarrisonSpeedMax", &["=", "2.5"]);
        parse_field(&mut data, "KillSpeedMin", &["=", "3.25"]);
        parse_field(&mut data, "SpeedMax", &["=", "4.75"]);
        parse_field(&mut data, "Acceleration", &["=", "1.05"]);
        parse_field(&mut data, "Braking", &["=", "0.92"]);
        parse_field(&mut data, "Friction", &["=", "0.88"]);
        parse_field(&mut data, "WaitAtStationTime", &["=", "3000"]);
        parse_field(&mut data, "RunningSound", &["=", "TrainRunning"]);
        parse_field(&mut data, "ClicketyClackSound", &["=", "TrainClickety"]);
        parse_field(&mut data, "WhistleSound", &["=", "TrainWhistle"]);
        parse_field(&mut data, "MeatyBounceSound", &["=", "TrainMeatyHit"]);
        parse_field(&mut data, "BigMetalBounceSound", &["=", "TrainBigMetalHit"]);
        parse_field(
            &mut data,
            "SmallMetalBounceSound",
            &["=", "TrainSmallMetalHit"],
        );

        assert_eq!(data.carriage_template_names.len(), 2);
        assert_eq!(data.carriage_template_names[0].as_str(), "TrainCarA");
        assert_eq!(data.carriage_template_names[1].as_str(), "TrainCarB");
        assert_eq!(data.path_prefix_name.as_str(), "TrainPath");
        assert_eq!(data.crash_fx_template_name.as_str(), "TrainCrashFX");
        assert!(data.is_locomotive);
        assert_eq!(data.running_garrison_speed_max, 2.5);
        assert_eq!(data.kill_speed_min, 3.25);
        assert_eq!(data.speed_max, 4.75);
        assert_eq!(data.acceleration, 1.05);
        assert_eq!(data.braking, 0.92);
        assert_eq!(data.friction, 0.88);
        assert_eq!(data.wait_at_station_time, 90);
        assert_eq!(data.running_sound, "TrainRunning");
        assert_eq!(data.clickety_clack_sound, "TrainClickety");
        assert_eq!(data.whistle_sound, "TrainWhistle");
        assert_eq!(data.meaty_impact_default_sound, "TrainMeatyHit");
        assert_eq!(data.big_metal_impact_default_sound, "TrainBigMetalHit");
        assert_eq!(data.small_metal_impact_default_sound, "TrainSmallMetalHit");
    }
}
