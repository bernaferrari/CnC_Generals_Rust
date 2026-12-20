//! Authored module data for `DynamicShroudClearingRangeUpdate`.

use std::any::Any;

use crate::object::dynamic_shroud::DynamicShroudConfig;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{
    DynamicShroudClearingRangeUpdateConfig, ModuleData, NameKeyType, RadiusDecalTemplateConfig,
};
use game_engine::common::thing::radius_decal_data::{
    RADIUS_DECAL_TEMPLATE_FIELDS, RadiusDecalTemplate,
};
use generals_game_domain::primitives::Real;

/// INI-configurable data for DynamicShroudClearingRangeUpdate.
#[derive(Clone, Debug)]
pub struct DynamicShroudClearingRangeUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Wait until shrink starts (frames).
    pub shrink_delay: u32,
    /// Shrink duration (frames).
    pub shrink_time: u32,
    /// Wait until grow starts (frames).
    pub grow_delay: u32,
    /// Grow duration (frames).
    pub grow_time: u32,
    /// Final vision range.
    pub final_vision: Real,
    /// How often to update vision range (frames).
    pub change_interval: u32,
    /// Update interval during grow phase (frames).
    pub grow_interval: u32,
    /// Whether to show spy satellite visual effects.
    pub do_spy_sat_fx: bool,
    /// Template for grid decals.
    pub grid_decal_template: RadiusDecalTemplate,
}

impl Default for DynamicShroudClearingRangeUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            shrink_delay: 0,
            shrink_time: 0,
            grow_delay: 0,
            grow_time: 0,
            final_vision: 0.0,
            change_interval: 0,
            grow_interval: 0,
            do_spy_sat_fx: false,
            grid_decal_template: RadiusDecalTemplate::default(),
        }
    }
}

impl DynamicShroudClearingRangeUpdateModuleData {
    pub fn sim_config(&self) -> DynamicShroudConfig {
        DynamicShroudConfig {
            shrink_delay: self.shrink_delay,
            shrink_time: self.shrink_time,
            grow_delay: self.grow_delay,
            grow_time: self.grow_time,
            final_vision: self.final_vision,
            change_interval: self.change_interval,
            grow_interval: self.grow_interval,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, DYNAMIC_SHROUD_UPDATE_FIELDS)
    }

    pub fn to_config(&self) -> DynamicShroudClearingRangeUpdateConfig {
        DynamicShroudClearingRangeUpdateConfig {
            shrink_delay: self.shrink_delay,
            shrink_time: self.shrink_time,
            grow_delay: self.grow_delay,
            grow_time: self.grow_time,
            final_vision: self.final_vision,
            change_interval: self.change_interval,
            grow_interval: self.grow_interval,
            do_spy_sat_fx: self.do_spy_sat_fx,
            grid_decal_template: RadiusDecalTemplateConfig {
                radius: self.grid_decal_template.radius,
                opacity: self.grid_decal_template.opacity,
                color: self.grid_decal_template.color,
                texture_name: self.grid_decal_template.texture_name.as_str().to_string(),
                shadow_type: self.grid_decal_template.shadow_type,
                min_opacity: self.grid_decal_template.min_opacity,
                max_opacity: self.grid_decal_template.max_opacity,
                opacity_throb_time: self.grid_decal_template.opacity_throb_time,
                only_visible_to_owning_player: self
                    .grid_decal_template
                    .only_visible_to_owning_player,
            },
        }
    }

    pub fn from_config(
        config: DynamicShroudClearingRangeUpdateConfig,
        module_tag_name_key: NameKeyType,
    ) -> Self {
        Self {
            module_tag_name_key,
            shrink_delay: config.shrink_delay,
            shrink_time: config.shrink_time,
            grow_delay: config.grow_delay,
            grow_time: config.grow_time,
            final_vision: config.final_vision,
            change_interval: config.change_interval,
            grow_interval: config.grow_interval,
            do_spy_sat_fx: config.do_spy_sat_fx,
            grid_decal_template: RadiusDecalTemplate {
                radius: config.grid_decal_template.radius,
                opacity: config.grid_decal_template.opacity,
                color: config.grid_decal_template.color,
                texture_name: AsciiString::from(&config.grid_decal_template.texture_name),
                shadow_type: config.grid_decal_template.shadow_type,
                min_opacity: config.grid_decal_template.min_opacity,
                max_opacity: config.grid_decal_template.max_opacity,
                opacity_throb_time: config.grid_decal_template.opacity_throb_time,
                only_visible_to_owning_player: config
                    .grid_decal_template
                    .only_visible_to_owning_player,
            },
        }
    }
}

impl ModuleData for DynamicShroudClearingRangeUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn get_dynamic_shroud_clearing_range_update_config(
        &self,
    ) -> Option<DynamicShroudClearingRangeUpdateConfig> {
        Some(self.to_config())
    }
}

#[inline]
fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_duration_frames(tokens: &[&str]) -> Result<u32, INIError> {
    let token = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_real(tokens: &[&str]) -> Result<Real, INIError> {
    let token = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    INI::parse_real(token)
}

fn parse_grid_decal_template(
    ini: &mut INI,
    data: &mut DynamicShroudClearingRangeUpdateModuleData,
    _tokens: &[&str],
) -> Result<(), INIError> {
    ini.init_from_ini_with_fields(&mut data.grid_decal_template, RADIUS_DECAL_TEMPLATE_FIELDS)
}

const DYNAMIC_SHROUD_UPDATE_FIELDS: &[FieldParse<DynamicShroudClearingRangeUpdateModuleData>] = &[
    FieldParse {
        token: "ChangeInterval",
        parse: |_, data, tokens| {
            data.change_interval = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "GrowInterval",
        parse: |_, data, tokens| {
            data.grow_interval = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ShrinkDelay",
        parse: |_, data, tokens| {
            data.shrink_delay = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ShrinkTime",
        parse: |_, data, tokens| {
            data.shrink_time = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "GrowDelay",
        parse: |_, data, tokens| {
            data.grow_delay = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "GrowTime",
        parse: |_, data, tokens| {
            data.grow_time = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "FinalVision",
        parse: |_, data, tokens| {
            data.final_vision = parse_real(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "GridDecalTemplate",
        parse: parse_grid_decal_template,
    },
];
