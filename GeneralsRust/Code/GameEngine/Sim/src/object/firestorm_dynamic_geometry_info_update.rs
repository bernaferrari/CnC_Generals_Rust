//! Authored module data for FirestormDynamicGeometryInfoUpdate.

use crate::helix_napalm::FirestormVisualDefinition;
use crate::object::dynamic_geometry_info_update::{
    DYNAMIC_GEOMETRY_INFO_UPDATE_FIELDS, DynamicGeometryInfoUpdateModuleData,
};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// INI-configurable data for FirestormDynamicGeometryInfoUpdate.
#[derive(Clone, Debug)]
pub struct FirestormDynamicGeometryInfoUpdateModuleData {
    pub base: DynamicGeometryInfoUpdateModuleData,
    pub visual: FirestormVisualDefinition,
    pub scorch_size: f32,
    pub delay_between_damage_frames: f32,
    pub damage_amount: f32,
    pub max_height_for_damage: f32,
}

impl Default for FirestormDynamicGeometryInfoUpdateModuleData {
    fn default() -> Self {
        Self {
            base: DynamicGeometryInfoUpdateModuleData::default(),
            visual: FirestormVisualDefinition::default(),
            scorch_size: 0.0,
            delay_between_damage_frames: 0.0,
            damage_amount: 0.0,
            max_height_for_damage: 20.0,
        }
    }
}

impl ModuleData for FirestormDynamicGeometryInfoUpdateModuleData {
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

impl FirestormDynamicGeometryInfoUpdateModuleData {
    // Original update uses an unsigned frame difference promoted to Real.
    pub fn damage_due_since(&self, frame: u32, previous: u32) -> bool {
        frame.wrapping_sub(previous) as f32 >= self.delay_between_damage_frames
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            DYNAMIC_GEOMETRY_INFO_UPDATE_FIELDS,
            FIRESTORM_DYNAMIC_GEOMETRY_INFO_UPDATE_FIELDS,
        )
    }
}

#[inline]
fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

pub const FIRESTORM_DYNAMIC_GEOMETRY_INFO_UPDATE_FIELDS: &[FieldParse<
    FirestormDynamicGeometryInfoUpdateModuleData,
>] = &[
    FieldParse {
        token: "DelayBetweenDamageFrames",
        parse: |_, data, tokens| {
            data.delay_between_damage_frames = INI::parse_duration_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DamageAmount",
        parse: |_, data, tokens| {
            data.damage_amount = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "MaxHeightForDamage",
        parse: |_, data, tokens| {
            data.max_height_for_damage = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "FXList",
        parse: |_, data, tokens| {
            data.visual.fx_list = Some(required_value(tokens)?.to_string());
            Ok(())
        },
    },
    FieldParse {
        token: "ParticleOffsetZ",
        parse: |_, data, tokens| {
            data.visual.particle_offset_z = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ScorchSize",
        parse: |_, data, tokens| {
            data.scorch_size = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ParticleSystem1",
        parse: |_, data, tokens| parse_particle_system(data, 0, tokens),
    },
    FieldParse {
        token: "ParticleSystem2",
        parse: |_, data, tokens| parse_particle_system(data, 1, tokens),
    },
    FieldParse {
        token: "ParticleSystem3",
        parse: |_, data, tokens| parse_particle_system(data, 2, tokens),
    },
    FieldParse {
        token: "ParticleSystem4",
        parse: |_, data, tokens| parse_particle_system(data, 3, tokens),
    },
    FieldParse {
        token: "ParticleSystem5",
        parse: |_, data, tokens| parse_particle_system(data, 4, tokens),
    },
    FieldParse {
        token: "ParticleSystem6",
        parse: |_, data, tokens| parse_particle_system(data, 5, tokens),
    },
    FieldParse {
        token: "ParticleSystem7",
        parse: |_, data, tokens| parse_particle_system(data, 6, tokens),
    },
    FieldParse {
        token: "ParticleSystem8",
        parse: |_, data, tokens| parse_particle_system(data, 7, tokens),
    },
    FieldParse {
        token: "ParticleSystem9",
        parse: |_, data, tokens| parse_particle_system(data, 8, tokens),
    },
    FieldParse {
        token: "ParticleSystem10",
        parse: |_, data, tokens| parse_particle_system(data, 9, tokens),
    },
    FieldParse {
        token: "ParticleSystem11",
        parse: |_, data, tokens| parse_particle_system(data, 10, tokens),
    },
    FieldParse {
        token: "ParticleSystem12",
        parse: |_, data, tokens| parse_particle_system(data, 11, tokens),
    },
    FieldParse {
        token: "ParticleSystem13",
        parse: |_, data, tokens| parse_particle_system(data, 12, tokens),
    },
    FieldParse {
        token: "ParticleSystem14",
        parse: |_, data, tokens| parse_particle_system(data, 13, tokens),
    },
    FieldParse {
        token: "ParticleSystem15",
        parse: |_, data, tokens| parse_particle_system(data, 14, tokens),
    },
    FieldParse {
        token: "ParticleSystem16",
        parse: |_, data, tokens| parse_particle_system(data, 15, tokens),
    },
];

fn parse_particle_system(
    data: &mut FirestormDynamicGeometryInfoUpdateModuleData,
    index: usize,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.visual.particle_systems[index] = Some(required_value(tokens)?.to_string());
    Ok(())
}
