//! Authored module data for MissileLauncherBuildingUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;

/// INI-configurable data for MissileLauncherBuildingUpdate.
#[derive(Clone, Debug, Default)]
pub struct MissileLauncherBuildingUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub special_power_template_name: String,
    pub door_open_time: u32,
    pub door_wait_open_time: u32,
    pub door_closing_time: u32,
    pub opening_fx: Option<String>,
    pub open_fx: Option<String>,
    pub waiting_to_close_fx: Option<String>,
    pub closing_fx: Option<String>,
    pub closed_fx: Option<String>,
    pub open_idle_audio: Option<String>,
}

impl_module_data!(MissileLauncherBuildingUpdateModuleData);

impl MissileLauncherBuildingUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, MISSILE_LAUNCHER_BUILDING_UPDATE_FIELDS)
    }
}

use crate::object::ini_parse::value_after_optional_eq as required_value;

const MISSILE_LAUNCHER_BUILDING_UPDATE_FIELDS: &[FieldParse<
    MissileLauncherBuildingUpdateModuleData,
>] = &[
    FieldParse {
        token: "SpecialPowerTemplate",
        parse: |_, data, tokens| {
            data.special_power_template_name = required_value(tokens)?.to_string();
            Ok(())
        },
    },
    FieldParse {
        token: "DoorOpenTime",
        parse: |_, data, tokens| {
            data.door_open_time = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DoorWaitOpenTime",
        parse: |_, data, tokens| {
            data.door_wait_open_time = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DoorCloseTime",
        parse: |_, data, tokens| {
            data.door_closing_time = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DoorOpeningFX",
        parse: |_, data, tokens| {
            data.opening_fx = Some(required_value(tokens)?.to_string());
            Ok(())
        },
    },
    FieldParse {
        token: "DoorOpenFX",
        parse: |_, data, tokens| {
            data.open_fx = Some(required_value(tokens)?.to_string());
            Ok(())
        },
    },
    FieldParse {
        token: "DoorWaitingToCloseFX",
        parse: |_, data, tokens| {
            data.waiting_to_close_fx = Some(required_value(tokens)?.to_string());
            Ok(())
        },
    },
    FieldParse {
        token: "DoorClosingFX",
        parse: |_, data, tokens| {
            data.closing_fx = Some(required_value(tokens)?.to_string());
            Ok(())
        },
    },
    FieldParse {
        token: "DoorClosedFX",
        parse: |_, data, tokens| {
            data.closed_fx = Some(required_value(tokens)?.to_string());
            Ok(())
        },
    },
    FieldParse {
        token: "DoorOpenIdleAudio",
        parse: |_, data, tokens| {
            data.open_idle_audio = Some(required_value(tokens)?.to_string());
            Ok(())
        },
    },
];
