//! Authored module data for ParkingPlaceBehavior.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Int, Real};

/// Module data for parking place behavior.
#[derive(Clone, Debug)]
pub struct ParkingPlaceBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Number of rows of parking spaces
    pub num_rows: Int,
    /// Number of columns (runways)
    pub num_cols: Int,
    /// Whether runways exist
    pub has_runways: Bool,
    /// Approach height for landing
    pub approach_height: Real,
    /// Landing deck height offset
    pub landing_deck_height_offset: Real,
    /// Whether to park in hangars
    pub park_in_hangars: Bool,
    /// Healing amount per second
    pub heal_amount: Real,
}

impl Default for ParkingPlaceBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            num_rows: 0,
            num_cols: 0,
            has_runways: false,
            approach_height: 0.0,
            landing_deck_height_offset: 0.0,
            park_in_hangars: false,
            heal_amount: 0.0,
        }
    }
}

impl ModuleData for ParkingPlaceBehaviorModuleData {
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

impl ParkingPlaceBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, PARKING_PLACE_BEHAVIOR_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_num_rows(
    _ini: &mut INI,
    data: &mut ParkingPlaceBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.num_rows = INI::parse_int(token)?;
    Ok(())
}

fn parse_num_cols(
    _ini: &mut INI,
    data: &mut ParkingPlaceBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.num_cols = INI::parse_int(token)?;
    Ok(())
}

fn parse_approach_height(
    _ini: &mut INI,
    data: &mut ParkingPlaceBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.approach_height = INI::parse_real(token)?;
    Ok(())
}

fn parse_landing_deck_height_offset(
    _ini: &mut INI,
    data: &mut ParkingPlaceBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.landing_deck_height_offset = INI::parse_real(token)?;
    Ok(())
}

fn parse_has_runways(
    _ini: &mut INI,
    data: &mut ParkingPlaceBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.has_runways = INI::parse_bool(token)?;
    Ok(())
}

fn parse_park_in_hangars(
    _ini: &mut INI,
    data: &mut ParkingPlaceBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.park_in_hangars = INI::parse_bool(token)?;
    Ok(())
}

fn parse_heal_amount_per_second(
    _ini: &mut INI,
    data: &mut ParkingPlaceBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.heal_amount = INI::parse_real(token)?;
    Ok(())
}

pub const PARKING_PLACE_BEHAVIOR_FIELDS: &[FieldParse<ParkingPlaceBehaviorModuleData>] = &[
    FieldParse {
        token: "NumRows",
        parse: parse_num_rows,
    },
    FieldParse {
        token: "NumCols",
        parse: parse_num_cols,
    },
    FieldParse {
        token: "ApproachHeight",
        parse: parse_approach_height,
    },
    FieldParse {
        token: "LandingDeckHeightOffset",
        parse: parse_landing_deck_height_offset,
    },
    FieldParse {
        token: "HasRunways",
        parse: parse_has_runways,
    },
    FieldParse {
        token: "ParkInHangars",
        parse: parse_park_in_hangars,
    },
    FieldParse {
        token: "HealAmountPerSecond",
        parse: parse_heal_amount_per_second,
    },
];
