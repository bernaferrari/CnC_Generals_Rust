//! Authored module data for BridgeBehavior, BridgeTowerBehavior, and BridgeScaffoldBehavior.

use std::any::Any;
use std::fmt;

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Real, UnsignedInt};

/// Configuration container for bridge towers.
#[derive(Debug, Clone, Default)]
pub struct BridgeTowerBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl BridgeTowerBehaviorModuleData {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse_from_ini(&mut self, _ini: &mut INI) -> Result<(), INIError> {
        // Tower behavior exposes no custom INI fields in the original implementation.
        Ok(())
    }
}

impl ModuleData for BridgeTowerBehaviorModuleData {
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

/// Time and location information for bridge effects.
#[derive(Debug, Clone)]
pub struct TimeAndLocationInfo {
    pub delay: UnsignedInt,
    pub bone_name: AsciiString,
}

impl TimeAndLocationInfo {
    pub fn new() -> Self {
        Self {
            delay: 0,
            bone_name: AsciiString::from(""),
        }
    }
}

impl Default for TimeAndLocationInfo {
    fn default() -> Self {
        Self::new()
    }
}

/// Bridge FX information.
#[derive(Debug, Clone)]
pub struct BridgeFXInfo {
    pub fx_name: Option<AsciiString>,
    pub fx: Option<String>,
    pub time_and_location_info: TimeAndLocationInfo,
}

impl BridgeFXInfo {
    pub fn new() -> Self {
        Self {
            fx_name: None,
            fx: None,
            time_and_location_info: TimeAndLocationInfo::new(),
        }
    }
}

/// Bridge OCL information.
#[derive(Debug, Clone)]
pub struct BridgeOCLInfo {
    pub ocl_name: Option<AsciiString>,
    pub ocl: Option<String>,
    pub time_and_location_info: TimeAndLocationInfo,
}

impl BridgeOCLInfo {
    pub fn new() -> Self {
        Self {
            ocl_name: None,
            ocl: None,
            time_and_location_info: TimeAndLocationInfo::new(),
        }
    }
}

#[inline]
fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_lateral_scaffold_speed_field(
    _ini: &mut INI,
    data: &mut BridgeBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.lateral_scaffold_speed = INI::parse_real(value)?;
    Ok(())
}

fn parse_vertical_scaffold_speed_field(
    _ini: &mut INI,
    data: &mut BridgeBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.vertical_scaffold_speed = INI::parse_real(value)?;
    Ok(())
}

pub fn parse_bridge_fx_field(
    _ini: &mut INI,
    data: &mut BridgeBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut fx_info = BridgeFXInfo::new();
    let mut iter = tokens.iter().copied().peekable();

    while let Some(token) = iter.next() {
        if token == "=" {
            continue;
        }

        if let Some(name) = token.strip_prefix("FX:") {
            fx_info.fx_name = Some(AsciiString::from(name));
            continue;
        }

        if token.eq_ignore_ascii_case("FX") {
            let next = iter.next().ok_or(INIError::InvalidData)?;
            let stripped = next.strip_prefix(':').unwrap_or(next);
            fx_info.fx_name = Some(AsciiString::from(stripped));
            continue;
        }

        if token.eq_ignore_ascii_case("Delay:") {
            let value = iter.next().ok_or(INIError::InvalidData)?;
            fx_info.time_and_location_info.delay = INI::parse_duration_unsigned_int(value)?;
            continue;
        }

        if let Some(value) = token.strip_prefix("Delay:") {
            let delay_value = if value.is_empty() {
                iter.next().ok_or(INIError::InvalidData)?
            } else {
                value
            };
            fx_info.time_and_location_info.delay = INI::parse_duration_unsigned_int(delay_value)?;
            continue;
        }

        if token.eq_ignore_ascii_case("Bone:") {
            let value = iter.next().ok_or(INIError::InvalidData)?;
            fx_info.time_and_location_info.bone_name = AsciiString::from(value);
            continue;
        }

        if let Some(value) = token.strip_prefix("Bone:") {
            let bone_value = if value.is_empty() {
                iter.next().ok_or(INIError::InvalidData)?
            } else {
                value
            };
            fx_info.time_and_location_info.bone_name = AsciiString::from(bone_value);
            continue;
        }
    }

    if fx_info.fx_name.is_none() {
        return Err(INIError::InvalidData);
    }

    data.fx.push(fx_info);
    Ok(())
}

pub fn parse_bridge_ocl_field(
    _ini: &mut INI,
    data: &mut BridgeBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut ocl_info = BridgeOCLInfo::new();
    let mut iter = tokens.iter().copied().peekable();

    while let Some(token) = iter.next() {
        if token == "=" {
            continue;
        }

        if let Some(name) = token.strip_prefix("OCL:") {
            ocl_info.ocl_name = Some(AsciiString::from(name));
            continue;
        }

        if token.eq_ignore_ascii_case("OCL") {
            let next = iter.next().ok_or(INIError::InvalidData)?;
            let stripped = next.strip_prefix(':').unwrap_or(next);
            ocl_info.ocl_name = Some(AsciiString::from(stripped));
            continue;
        }

        if token.eq_ignore_ascii_case("Delay:") {
            let value = iter.next().ok_or(INIError::InvalidData)?;
            ocl_info.time_and_location_info.delay = INI::parse_duration_unsigned_int(value)?;
            continue;
        }

        if let Some(value) = token.strip_prefix("Delay:") {
            let delay_value = if value.is_empty() {
                iter.next().ok_or(INIError::InvalidData)?
            } else {
                value
            };
            ocl_info.time_and_location_info.delay = INI::parse_duration_unsigned_int(delay_value)?;
            continue;
        }

        if token.eq_ignore_ascii_case("Bone:") {
            let value = iter.next().ok_or(INIError::InvalidData)?;
            ocl_info.time_and_location_info.bone_name = AsciiString::from(value);
            continue;
        }

        if let Some(value) = token.strip_prefix("Bone:") {
            let bone_value = if value.is_empty() {
                iter.next().ok_or(INIError::InvalidData)?
            } else {
                value
            };
            ocl_info.time_and_location_info.bone_name = AsciiString::from(bone_value);
            continue;
        }
    }

    if ocl_info.ocl_name.is_none() {
        return Err(INIError::InvalidData);
    }

    data.ocl.push(ocl_info);
    Ok(())
}

const BRIDGE_BEHAVIOR_FIELDS: &[FieldParse<BridgeBehaviorModuleData>] = &[
    FieldParse {
        token: "LateralScaffoldSpeed",
        parse: parse_lateral_scaffold_speed_field,
    },
    FieldParse {
        token: "VerticalScaffoldSpeed",
        parse: parse_vertical_scaffold_speed_field,
    },
    FieldParse {
        token: "BridgeDieFX",
        parse: parse_bridge_fx_field,
    },
    FieldParse {
        token: "BridgeDieOCL",
        parse: parse_bridge_ocl_field,
    },
];

/// BridgeBehaviorModuleData - Configuration for Bridge behavior.
#[derive(Clone)]
pub struct BridgeBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub lateral_scaffold_speed: Real,
    pub vertical_scaffold_speed: Real,
    pub fx: Vec<BridgeFXInfo>,
    pub ocl: Vec<BridgeOCLInfo>,
}

impl BridgeBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            lateral_scaffold_speed: 1.0,
            vertical_scaffold_speed: 1.0,
            fx: Vec::new(),
            ocl: Vec::new(),
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.fx.clear();
        self.ocl.clear();
        ini.init_from_ini_with_fields(self, BRIDGE_BEHAVIOR_FIELDS)
    }
}

impl Default for BridgeBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for BridgeBehaviorModuleData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BridgeBehaviorModuleData")
            .field("lateral_scaffold_speed", &self.lateral_scaffold_speed)
            .field("vertical_scaffold_speed", &self.vertical_scaffold_speed)
            .field("fx_count", &self.fx.len())
            .field("ocl_count", &self.ocl.len())
            .finish()
    }
}

impl ModuleData for BridgeBehaviorModuleData {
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

/// Configuration container for bridge scaffolds.
#[derive(Debug, Clone)]
pub struct BridgeScaffoldBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub default_lateral_speed: f32,
    pub default_vertical_speed: f32,
}

impl BridgeScaffoldBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            default_lateral_speed: 1.0,
            default_vertical_speed: 1.0,
        }
    }

    pub fn parse_from_ini(&mut self, _ini: &mut INI) -> Result<(), INIError> {
        // No custom INI fields are defined for bridge scaffolds; the behavior configures itself
        // at runtime using the owning bridge's parameters.
        Ok(())
    }
}

impl Default for BridgeScaffoldBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for BridgeScaffoldBehaviorModuleData {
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
