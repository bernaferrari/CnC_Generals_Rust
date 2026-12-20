//! Authored module data for DefaultProductionExitUpdate,
//! QueueProductionExitUpdate, and SupplyCenterProductionExitUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use glam::Vec3;

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

/// Module data for `DefaultProductionExitUpdate`.
#[derive(Debug, Clone, Default)]
pub struct DefaultProductionExitModuleData {
    pub module_tag_name_key: NameKeyType,
    pub unit_create_point: Vec3,
    pub natural_rally_point: Vec3,
    pub use_spawn_rally_point: bool,
}

impl DefaultProductionExitModuleData {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, DEFAULT_PRODUCTION_EXIT_FIELDS)
    }
}

impl ModuleData for DefaultProductionExitModuleData {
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

fn parse_coord3d_filtered(tokens: &[&str]) -> Result<Vec3, INIError> {
    let values: Vec<&str> = tokens.iter().copied().filter(|t| *t != "=").collect();
    let (x, y, z) = INI::parse_coord_3d(&values)?;
    Ok(Vec3::new(x, y, z))
}

const DEFAULT_PRODUCTION_EXIT_FIELDS: &[FieldParse<DefaultProductionExitModuleData>] = &[
    FieldParse {
        token: "UnitCreatePoint",
        parse: |_ini, data, tokens| {
            data.unit_create_point = parse_coord3d_filtered(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "NaturalRallyPoint",
        parse: |_ini, data, tokens| {
            data.natural_rally_point = parse_coord3d_filtered(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "UseSpawnRallyPoint",
        parse: |_ini, data, tokens| {
            data.use_spawn_rally_point = INI::parse_bool(first_value_token(tokens)?)?;
            Ok(())
        },
    },
];

/// Module data for `QueueProductionExitUpdate`.
#[derive(Debug, Clone, Default)]
pub struct QueueProductionExitModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Unit creation point in model space (relative to building)
    pub unit_create_point: Vec3,
    /// Natural rally point in model space
    pub natural_rally_point: Vec3,
    /// Delay between unit exits (in frames)
    pub exit_delay: u32,
    /// Initial burst count (units that can exit rapidly at start)
    pub initial_burst: u32,
    /// Allow airborne creation (units spawn in air)
    pub allow_airborne_creation: bool,
}

impl QueueProductionExitModuleData {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, QUEUE_PRODUCTION_EXIT_FIELDS)
    }
}

impl ModuleData for QueueProductionExitModuleData {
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

fn parse_coord3d_raw(tokens: &[&str]) -> Result<Vec3, INIError> {
    let (x, y, z) = INI::parse_coord_3d(tokens)?;
    Ok(Vec3::new(x, y, z))
}

const QUEUE_PRODUCTION_EXIT_FIELDS: &[FieldParse<QueueProductionExitModuleData>] = &[
    FieldParse {
        token: "UnitCreatePoint",
        parse: |_ini, data, tokens| {
            data.unit_create_point = parse_coord3d_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "NaturalRallyPoint",
        parse: |_ini, data, tokens| {
            data.natural_rally_point = parse_coord3d_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ExitDelay",
        parse: |_ini, data, tokens| {
            data.exit_delay = INI::parse_duration_unsigned_int(first_value_token(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "InitialBurst",
        parse: |_ini, data, tokens| {
            data.initial_burst = INI::parse_unsigned_int(first_value_token(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "AllowAirborneCreation",
        parse: |_ini, data, tokens| {
            data.allow_airborne_creation = INI::parse_bool(first_value_token(tokens)?)?;
            Ok(())
        },
    },
];

/// Module data for `SupplyCenterProductionExitUpdate`.
#[derive(Debug, Clone, Default)]
pub struct SupplyCenterProductionExitModuleData {
    pub module_tag_name_key: NameKeyType,
    pub unit_create_point: Vec3,
    pub natural_rally_point: Vec3,
    pub grant_temporary_stealth_frames: u32,
}

impl SupplyCenterProductionExitModuleData {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SUPPLY_CENTER_PRODUCTION_EXIT_FIELDS)
    }
}

impl ModuleData for SupplyCenterProductionExitModuleData {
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

pub const SUPPLY_CENTER_PRODUCTION_EXIT_FIELDS: &[FieldParse<
    SupplyCenterProductionExitModuleData,
>] = &[
    FieldParse {
        token: "UnitCreatePoint",
        parse: |_ini, data, tokens| {
            let (x, y, z) = INI::parse_coord_3d_ordered(tokens)?;
            data.unit_create_point = Vec3::new(x, y, z);
            Ok(())
        },
    },
    FieldParse {
        token: "NaturalRallyPoint",
        parse: |_ini, data, tokens| {
            let (x, y, z) = INI::parse_coord_3d_ordered(tokens)?;
            data.natural_rally_point = Vec3::new(x, y, z);
            Ok(())
        },
    },
    FieldParse {
        token: "GrantTemporaryStealth",
        parse: |_ini, data, tokens| {
            data.grant_temporary_stealth_frames =
                INI::parse_duration_unsigned_int(first_value_token(tokens)?)?;
            Ok(())
        },
    },
];
