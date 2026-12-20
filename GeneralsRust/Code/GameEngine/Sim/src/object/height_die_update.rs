//! Authored module data for HeightDieUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Module data for HeightDieUpdate.
/// Matches C++ `HeightDieUpdateModuleData` fields from `HeightDieUpdate.h`.
#[derive(Clone, Debug)]
pub struct HeightDieUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Die at this height above terrain
    pub target_height_above_terrain: f32,
    /// Target height considers terrain AND structure height underneath us
    pub target_height_includes_structures: bool,
    /// Don't detonate unless moving in downward z dir
    pub only_when_moving_down: bool,
    /// Destroy any attached particle system when below this height (HACK)
    pub destroy_attached_particles_at_height: f32,
    /// Snap to the ground when killed
    pub snap_to_ground_on_death: bool,
    /// Don't explode before this time (frames)
    pub initial_delay: u32,
}

impl Default for HeightDieUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            target_height_above_terrain: 0.0,
            target_height_includes_structures: false,
            only_when_moving_down: false,
            destroy_attached_particles_at_height: -1.0,
            snap_to_ground_on_death: false,
            initial_delay: 0,
        }
    }
}

impl ModuleData for HeightDieUpdateModuleData {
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

impl HeightDieUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, HEIGHT_DIE_UPDATE_FIELDS)
    }
}

fn first_value<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

const HEIGHT_DIE_UPDATE_FIELDS: &[FieldParse<HeightDieUpdateModuleData>] = &[
    FieldParse {
        token: "TargetHeight",
        parse: |_ini, data, tokens| {
            data.target_height_above_terrain = INI::parse_real(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TargetHeightIncludesStructures",
        parse: |_ini, data, tokens| {
            data.target_height_includes_structures = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "OnlyWhenMovingDown",
        parse: |_ini, data, tokens| {
            data.only_when_moving_down = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DestroyAttachedParticlesAtHeight",
        parse: |_ini, data, tokens| {
            data.destroy_attached_particles_at_height = INI::parse_real(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SnapToGroundOnDeath",
        parse: |_ini, data, tokens| {
            data.snap_to_ground_on_death = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "InitialDelay",
        parse: |_ini, data, tokens| {
            data.initial_delay = INI::parse_duration_unsigned_int(first_value(tokens)?)?;
            Ok(())
        },
    },
];
