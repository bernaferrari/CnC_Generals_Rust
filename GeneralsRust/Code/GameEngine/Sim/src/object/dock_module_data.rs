//! Authored module data for dock update modules:
//! `DockUpdate`, `RepairDockUpdate`, `SupplyCenterDockUpdate`,
//! `PrisonDockUpdate`, `RailedTransportDockUpdate`, and
//! `SupplyWarehouseDockUpdate`.

use crate::railed_transport::{RailedDockConfig, RailedDockDefinition};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Base dock update module data.
#[derive(Debug, Clone)]
pub struct DockUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// A positive number is an absolute, DYNAMIC_APPROACH_VECTOR_FLAG means dynamic vector.
    pub number_approach_positions_data: i32,
    pub is_allow_passthrough: bool,
}

impl DockUpdateModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            number_approach_positions_data: 0,
            is_allow_passthrough: true,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, DOCK_UPDATE_FIELDS)
    }
}

impl Default for DockUpdateModuleData {
    fn default() -> Self {
        Self::new()
    }
}

pub type DockUpdateData = DockUpdateModuleData;

impl ModuleData for DockUpdateModuleData {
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

fn parse_number_approach_positions(
    _ini: &mut INI,
    data: &mut DockUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.number_approach_positions_data = INI::parse_int(token)?;
    Ok(())
}

fn parse_allows_passthrough(
    _ini: &mut INI,
    data: &mut DockUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.is_allow_passthrough = INI::parse_bool(token)?;
    Ok(())
}

pub const DOCK_UPDATE_FIELDS: &[FieldParse<DockUpdateModuleData>] = &[
    FieldParse {
        token: "NumberApproachPositions",
        parse: parse_number_approach_positions,
    },
    FieldParse {
        token: "AllowsPassthrough",
        parse: parse_allows_passthrough,
    },
];

/// Repair dock for vehicle repair.
#[derive(Debug, Clone)]
pub struct RepairDockUpdateData {
    /// Base dock data
    pub base: DockUpdateModuleData,
    /// Frames required for full heal
    pub frames_for_full_heal: f32,
}

impl RepairDockUpdateData {
    pub fn new() -> Self {
        Self {
            base: DockUpdateModuleData::default(),
            frames_for_full_heal: 1.0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            DOCK_UPDATE_FIELDS,
            REPAIR_DOCK_UPDATE_FIELDS,
        )
    }
}

impl Default for RepairDockUpdateData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for RepairDockUpdateData {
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

pub fn parse_time_for_full_heal(
    _ini: &mut INI,
    data: &mut RepairDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.frames_for_full_heal = INI::parse_duration_real(token)?;
    Ok(())
}

pub const REPAIR_DOCK_UPDATE_FIELDS: &[FieldParse<RepairDockUpdateData>] = &[FieldParse {
    token: "TimeForFullHeal",
    parse: parse_time_for_full_heal,
}];

/// Supply center dock data.
#[derive(Debug, Clone)]
pub struct SupplyCenterDockUpdateData {
    /// Base dock data
    pub base: DockUpdateModuleData,
    /// Temporary stealth grant frames
    pub grant_temporary_stealth_frames: u32,
}

impl SupplyCenterDockUpdateData {
    pub fn new() -> Self {
        Self {
            base: DockUpdateModuleData::default(),
            grant_temporary_stealth_frames: 0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            DOCK_UPDATE_FIELDS,
            SUPPLY_CENTER_DOCK_UPDATE_FIELDS,
        )
    }
}

impl Default for SupplyCenterDockUpdateData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for SupplyCenterDockUpdateData {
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

fn parse_grant_temporary_stealth(
    _ini: &mut INI,
    data: &mut SupplyCenterDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.grant_temporary_stealth_frames = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

pub const SUPPLY_CENTER_DOCK_UPDATE_FIELDS: &[FieldParse<SupplyCenterDockUpdateData>] = &[
    FieldParse {
        token: "GrantTemporaryStealth",
        parse: parse_grant_temporary_stealth,
    },
];

/// Prison dock configuration data (no extra fields beyond DockUpdate).
#[derive(Debug, Clone)]
pub struct PrisonDockUpdateData {
    pub base: DockUpdateData,
}

impl Default for PrisonDockUpdateData {
    fn default() -> Self {
        Self {
            base: DockUpdateData::default(),
        }
    }
}

impl ModuleData for PrisonDockUpdateData {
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

/// Railed transport dock configuration data.
#[derive(Debug, Clone)]
pub struct RailedTransportDockUpdateData {
    /// Base dock data
    pub base: DockUpdateData,
    pub motion: RailedDockConfig,
}

impl Default for RailedTransportDockUpdateData {
    fn default() -> Self {
        Self {
            base: DockUpdateData::default(),
            motion: RailedDockConfig::default(),
        }
    }
}

impl RailedTransportDockUpdateData {
    pub fn definition(&self) -> RailedDockDefinition {
        RailedDockDefinition {
            motion: self.motion,
            approach_positions: self.base.number_approach_positions_data,
            allows_passthrough: self.base.is_allow_passthrough,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            DOCK_UPDATE_FIELDS,
            RAILED_TRANSPORT_DOCK_UPDATE_FIELDS,
        )
    }
}

impl ModuleData for RailedTransportDockUpdateData {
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

fn parse_pull_inside_duration(
    _ini: &mut INI,
    data: &mut RailedTransportDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.motion.pull_frames = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_push_outside_duration(
    _ini: &mut INI,
    data: &mut RailedTransportDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.motion.push_frames = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_tolerance_distance(
    _ini: &mut INI,
    data: &mut RailedTransportDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.motion.tolerance = INI::parse_real(token)?;
    Ok(())
}

pub const RAILED_TRANSPORT_DOCK_UPDATE_FIELDS: &[FieldParse<RailedTransportDockUpdateData>] = &[
    FieldParse {
        token: "PullInsideDuration",
        parse: parse_pull_inside_duration,
    },
    FieldParse {
        token: "PushOutsideDuration",
        parse: parse_push_outside_duration,
    },
    FieldParse {
        token: "ToleranceDistance",
        parse: parse_tolerance_distance,
    },
];

/// Supply warehouse dock configuration data.
#[derive(Debug, Clone)]
pub struct SupplyWarehouseDockUpdateData {
    /// Base dock data
    pub base: DockUpdateData,
    /// Starting number of supply boxes
    pub starting_boxes: i32,
    /// Whether to delete warehouse when empty
    pub delete_when_empty: bool,
}

impl SupplyWarehouseDockUpdateData {
    pub fn new() -> Self {
        Self {
            base: DockUpdateData::default(),
            starting_boxes: 1,
            delete_when_empty: false,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SUPPLY_WAREHOUSE_DOCK_UPDATE_FIELDS)
    }
}

impl Default for SupplyWarehouseDockUpdateData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for SupplyWarehouseDockUpdateData {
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

fn parse_number_approach_positions_via_base(
    _ini: &mut INI,
    data: &mut SupplyWarehouseDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.base.number_approach_positions_data = INI::parse_int(token)?;
    Ok(())
}

fn parse_allows_passthrough_via_base(
    _ini: &mut INI,
    data: &mut SupplyWarehouseDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.base.is_allow_passthrough = INI::parse_bool(token)?;
    Ok(())
}

fn parse_starting_boxes(
    _ini: &mut INI,
    data: &mut SupplyWarehouseDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.starting_boxes = INI::parse_int(token)?;
    Ok(())
}

fn parse_delete_when_empty(
    _ini: &mut INI,
    data: &mut SupplyWarehouseDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.delete_when_empty = INI::parse_bool(token)?;
    Ok(())
}

pub const SUPPLY_WAREHOUSE_DOCK_UPDATE_FIELDS: &[FieldParse<SupplyWarehouseDockUpdateData>] = &[
    FieldParse {
        token: "NumberApproachPositions",
        parse: parse_number_approach_positions_via_base,
    },
    FieldParse {
        token: "AllowsPassthrough",
        parse: parse_allows_passthrough_via_base,
    },
    FieldParse {
        token: "StartingBoxes",
        parse: parse_starting_boxes,
    },
    FieldParse {
        token: "DeleteWhenEmpty",
        parse: parse_delete_when_empty,
    },
];
