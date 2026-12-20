//! Authored module data and INI field table for `ProductionUpdateComplete`.
//!
//! Moved from `GameLogic/src/object/production/production_update_complete.rs`.
//! Kept separate from `Sim/src/object/production_update.rs`.

use std::any::Any;

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use game_engine::common::thing::update_module::DisabledMaskType;

/// Quantity modifier for multi-unit production
/// Matches C++ QuantityModifier struct from ProductionUpdate.h line 94
#[derive(Debug, Clone)]
pub struct QuantityModifier {
    /// Template name of the unit
    pub template_name: String,
    /// How many to produce (e.g., 4 for Red Guards)
    pub quantity: i32,
}

fn parse_int_field(
    _ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
    setter: fn(&mut ProductionUpdateModuleData, i32),
) -> Result<(), INIError> {
    let value = tokens
        .first()
        .ok_or(INIError::InvalidData)?
        .parse::<i32>()
        .map_err(|_| INIError::InvalidData)?;
    setter(data, value);
    Ok(())
}

fn parse_duration_field(
    _ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
    setter: fn(&mut ProductionUpdateModuleData, u32),
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    let value = INI::parse_duration_unsigned_int(token)?;
    setter(data, value);
    Ok(())
}

fn parse_max_queue_entries(
    ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_int_field(ini, data, tokens, |d, v| {
        d.max_queue_entries = v.max(0) as usize;
    })
}

fn parse_num_door_animations(
    ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_int_field(ini, data, tokens, |d, v| d.num_door_animations = v)
}

fn parse_door_opening_time(
    ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_duration_field(ini, data, tokens, |d, v| d.door_opening_time = v)
}

fn parse_door_wait_open_time(
    ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_duration_field(ini, data, tokens, |d, v| d.door_wait_open_time = v)
}

fn parse_door_closing_time(
    ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_duration_field(ini, data, tokens, |d, v| d.door_closing_time = v)
}

fn parse_construction_complete_duration(
    ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_duration_field(ini, data, tokens, |d, v| {
        d.construction_complete_duration = v
    })
}

fn parse_quantity_modifier(
    _ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = tokens.first().ok_or(INIError::InvalidData)?;
    let count = tokens
        .get(1)
        .map(|token| token.parse::<i32>().unwrap_or(1))
        .unwrap_or(1);
    data.quantity_modifiers.push(QuantityModifier {
        template_name: (*name).to_string(),
        quantity: count,
    });
    Ok(())
}

fn parse_disabled_types_to_process(
    _ini: &mut INI,
    data: &mut ProductionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut mask = DisabledMaskType::none();
    for token in tokens {
        let upper = token.trim().trim_matches(',').to_ascii_uppercase();
        if upper == "NONE" {
            mask = DisabledMaskType::none();
            continue;
        }
        let cleaned = upper.strip_prefix("DISABLED_").unwrap_or(&upper);
        match cleaned {
            "DEFAULT" => mask |= DisabledMaskType::DISABLED_DEFAULT,
            "HACKED" => mask |= DisabledMaskType::DISABLED_HACKED,
            "EMP" => mask |= DisabledMaskType::DISABLED_EMP,
            "HELD" => mask |= DisabledMaskType::HELD,
            "PARALYZED" => mask |= DisabledMaskType::PARALYZED,
            "UNMANNED" => mask |= DisabledMaskType::DISABLED_UNMANNED,
            "UNDERPOWERED" => mask |= DisabledMaskType::DISABLED_UNDERPOWERED,
            "FREEFALL" => mask |= DisabledMaskType::DISABLED_FREEFALL,
            "AWESTRUCK" => mask |= DisabledMaskType::DISABLED_AWESTRUCK,
            "BRAINWASHED" => mask |= DisabledMaskType::DISABLED_BRAINWASHED,
            "SUBDUED" => mask |= DisabledMaskType::DISABLED_SUBDUED,
            "SCRIPT_DISABLED" => mask |= DisabledMaskType::DISABLED_SCRIPT_DISABLED,
            "SCRIPT_UNDERPOWERED" => mask |= DisabledMaskType::DISABLED_SCRIPT_UNDERPOWERED,
            "ANY" => {
                mask = DisabledMaskType::all();
                break;
            }
            _ => {}
        }
    }
    data.disabled_types_to_process = mask;
    Ok(())
}

const PRODUCTION_UPDATE_FIELDS: &[FieldParse<ProductionUpdateModuleData>] = &[
    FieldParse {
        token: "MaxQueueEntries",
        parse: parse_max_queue_entries,
    },
    FieldParse {
        token: "NumDoorAnimations",
        parse: parse_num_door_animations,
    },
    FieldParse {
        token: "DoorOpeningTime",
        parse: parse_door_opening_time,
    },
    FieldParse {
        token: "DoorWaitOpenTime",
        parse: parse_door_wait_open_time,
    },
    FieldParse {
        token: "DoorCloseTime",
        parse: parse_door_closing_time,
    },
    FieldParse {
        token: "ConstructionCompleteDuration",
        parse: parse_construction_complete_duration,
    },
    FieldParse {
        token: "QuantityModifier",
        parse: parse_quantity_modifier,
    },
    FieldParse {
        token: "DisabledTypesToProcess",
        parse: parse_disabled_types_to_process,
    },
];

/// Module configuration data
/// Matches C++ ProductionUpdateModuleData from ProductionUpdate.h lines 101-117
#[derive(Debug, Clone)]
pub struct ProductionUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Number of door animations
    pub num_door_animations: i32,
    /// Door opening time in frames
    pub door_opening_time: u32,
    /// Door wait open time in frames
    pub door_wait_open_time: u32,
    /// Door closing time in frames
    pub door_closing_time: u32,
    /// Construction complete animation duration
    pub construction_complete_duration: u32,
    /// Quantity modifiers for multi-unit production
    pub quantity_modifiers: Vec<QuantityModifier>,
    /// Maximum queue entries (9 in C++)
    pub max_queue_entries: usize,
    /// Disabled types to process (C++ DisabledTypesToProcess)
    pub disabled_types_to_process: DisabledMaskType,
}

impl Default for ProductionUpdateModuleData {
    fn default() -> Self {
        // Matches C++ ProductionUpdateModuleData constructor line 76
        Self {
            module_tag_name_key: 0,
            num_door_animations: 0,
            door_opening_time: 0,
            door_wait_open_time: 0,
            door_closing_time: 0,
            construction_complete_duration: 0,
            quantity_modifiers: Vec::new(),
            max_queue_entries: 9, // C++ default line 85
            disabled_types_to_process: DisabledMaskType::HELD,
        }
    }
}

impl ModuleData for ProductionUpdateModuleData {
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

impl ProductionUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, PRODUCTION_UPDATE_FIELDS)
    }
}
