//! DynamicShroudClearingRangeUpdate - Rust conversion of C++ DynamicShroudClearingRangeUpdate
//!
//! Changes the object's shroud clearing range over time with grow/sustain/shrink phases.
//! Used for spy satellite and similar revealing effects.
//! Author: Graham Smallwood, August 2002 (C++ version)
//! Rust conversion: 2025

use crate::common::{
    AsciiString, Coord3D, CoordOrigin, LegacyModuleData as RealLegacyModuleData, ModuleData,
    ObjectID, RadiusDecal, RadiusDecalTemplate, Real, UnsignedInt, SHADOW_NAMES,
};
use crate::helpers::TheGameLogic;
use crate::modules::{
    BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime, UPDATE_SLEEP_NONE,
};
use crate::object::behavior::behavior_module::{xfer_update_module_base_state, BehaviorModuleData};
use crate::object::Object as GameObject;
use crate::player::ThePlayerList;
use game_engine::common::ini::{FieldParse, INIError, INI};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{
    DynamicShroudClearingRangeUpdateConfig, Module, ModuleData as EngineModuleData, NameKeyType,
    RadiusDecalTemplateConfig,
};
use generals_sim::object::dynamic_shroud::{
    grid_decal_planar_positions, DynamicShroudConfig, DynamicShroudGridFrame, DynamicShroudRuntime,
    GRID_FX_DECAL_COUNT,
};
use std::sync::{Arc, RwLock, Weak};

/// Wave 383: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub use generals_sim::object::dynamic_shroud::DynamicShroudState as DSCRUState;

/// INI-configurable data for DynamicShroudClearingRangeUpdate
#[derive(Clone, Debug)]
pub struct DynamicShroudClearingRangeUpdateModuleData {
    pub base: BehaviorModuleData,
    /// Wait until shrink starts (frames)
    pub shrink_delay: u32,
    /// Shrink duration (frames)
    pub shrink_time: u32,
    /// Wait until grow starts (frames)
    pub grow_delay: u32,
    /// Grow duration (frames)
    pub grow_time: u32,
    /// Final vision range
    pub final_vision: Real,
    /// How often to update vision range (frames)
    pub change_interval: u32,
    /// Update interval during grow phase (frames)
    pub grow_interval: u32,
    /// Whether to show spy satellite visual effects
    pub do_spy_sat_fx: bool,
    /// Template for grid decals
    pub grid_decal_template: RadiusDecalTemplate,
}

impl Default for DynamicShroudClearingRangeUpdateModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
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
    pub(crate) fn sim_config(&self) -> DynamicShroudConfig {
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

    fn to_config(&self) -> DynamicShroudClearingRangeUpdateConfig {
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

    pub(crate) fn from_config(
        config: DynamicShroudClearingRangeUpdateConfig,
        module_tag_name_key: NameKeyType,
    ) -> Self {
        let mut base = BehaviorModuleData::default();
        EngineModuleData::set_module_tag_name_key(&mut base, module_tag_name_key);
        Self {
            base,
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

impl Snapshotable for DynamicShroudClearingRangeUpdateModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

impl RealLegacyModuleData for DynamicShroudClearingRangeUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        EngineModuleData::set_module_tag_name_key(&mut self.base, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        EngineModuleData::get_module_tag_name_key(&self.base)
    }

    fn get_dynamic_shroud_clearing_range_update_config(
        &self,
    ) -> Option<DynamicShroudClearingRangeUpdateConfig> {
        Some(self.to_config())
    }
}

impl EngineModuleData for DynamicShroudClearingRangeUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        RealLegacyModuleData::set_module_tag_name_key(self, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        RealLegacyModuleData::get_module_tag_name_key(self)
    }

    fn get_dynamic_shroud_clearing_range_update_config(
        &self,
    ) -> Option<DynamicShroudClearingRangeUpdateConfig> {
        Some(self.to_config())
    }
}

impl ModuleData for DynamicShroudClearingRangeUpdateModuleData {
    fn get_dynamic_shroud_clearing_range_update_config(
        &self,
    ) -> Option<DynamicShroudClearingRangeUpdateConfig> {
        Some(self.to_config())
    }
}

fn parse_duration_frames(tokens: &[&str]) -> Result<u32, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_real(tokens: &[&str]) -> Result<Real, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_real(token)
}

fn parse_radius_decal_texture(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.texture_name = crate::common::AsciiString::from(*token);
    Ok(())
}

fn parse_radius_decal_style(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.shadow_type = INI::parse_bit_string_32(tokens, &SHADOW_NAMES)?;
    Ok(())
}

fn parse_radius_decal_opacity_min(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.min_opacity = INI::parse_percent_to_real(token)?;
    data.opacity = data.min_opacity;
    Ok(())
}

fn parse_radius_decal_opacity_max(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.max_opacity = INI::parse_percent_to_real(token)?;
    data.opacity = data.max_opacity;
    Ok(())
}

fn parse_radius_decal_opacity_throb_time(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.opacity_throb_time = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_radius_decal_color(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    // Retain the existing single packed-u32 Rust fixture adapter separately
    // from C++ RadiusDecal.cpp:94-109's ordered INI::parseColorInt grammar.
    let mut values = tokens.iter().copied().filter(|value| *value != "=");
    if let Some(value) = values.next() {
        if values.next().is_none() {
            if let Ok(packed) = value.parse::<u32>() {
                data.color = packed;
                return Ok(());
            }
        }
    }
    data.color = INI::parse_color_int_ordered(tokens)?;
    Ok(())
}

fn parse_radius_decal_only_visible(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.only_visible_to_owning_player = INI::parse_bool(token)?;
    Ok(())
}

const RADIUS_DECAL_TEMPLATE_FIELDS: &[FieldParse<RadiusDecalTemplate>] = &[
    FieldParse {
        token: "Texture",
        parse: parse_radius_decal_texture,
    },
    FieldParse {
        token: "Style",
        parse: parse_radius_decal_style,
    },
    FieldParse {
        token: "OpacityMin",
        parse: parse_radius_decal_opacity_min,
    },
    FieldParse {
        token: "OpacityMax",
        parse: parse_radius_decal_opacity_max,
    },
    FieldParse {
        token: "OpacityThrobTime",
        parse: parse_radius_decal_opacity_throb_time,
    },
    FieldParse {
        token: "Color",
        parse: parse_radius_decal_color,
    },
    FieldParse {
        token: "OnlyVisibleToOwningPlayer",
        parse: parse_radius_decal_only_visible,
    },
];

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

/// DynamicShroudClearingRangeUpdate - manages shroud clearing range over time
pub struct DynamicShroudClearingRangeUpdate {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,

    /// Simulation-owned C++ countdown/runtime state.
    runtime: DynamicShroudRuntime,
    /// Grid decals for visual effect
    grid_decals: Vec<RadiusDecal>,
}

impl DynamicShroudClearingRangeUpdate {
    pub fn new(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Self::new_with_module_data(object, module_data)
    }

    pub(crate) fn new_with_module_data(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let guard = module_data.read();
        let data = guard
            .downcast_ref::<DynamicShroudClearingRangeUpdateModuleData>()
            .ok_or("DynamicShroudClearingRangeUpdateModuleData expected")?;
        let config = data.sim_config();
        drop(guard);
        // Get native clearing range from object
        let native_clearing_range = if let Ok(obj) = object.read() {
            obj.get_shroud_clearing_range()
        } else {
            200.0 // Sensible default
        };

        // Initialize grid decals
        let mut grid_decals = Vec::with_capacity(GRID_FX_DECAL_COUNT);
        for _ in 0..GRID_FX_DECAL_COUNT {
            let mut decal = RadiusDecal::new(Coord3D::origin(), 0.0);
            decal.clear();
            grid_decals.push(decal);
        }

        Ok(Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            next_call_frame_and_phase: 0,
            runtime: DynamicShroudRuntime::new(
                config,
                TheGameLogic::get_frame(),
                native_clearing_range,
            ),
            grid_decals,
        })
    }

    /// Create grid decals for visual effect
    fn create_grid_decals(&mut self, template: &RadiusDecalTemplate, radius: Real, pos: &Coord3D) {
        // Wave 383: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let owner_index = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        })
        .and_then(|obj| {
            obj.read()
                .ok()
                .and_then(|o| o.with_controlling_player(|p| p.get_player_index()))
        });
        let __player_list_arc = ThePlayerList();
        let local_index = __player_list_arc
            .read()
            .ok()
            .map(|list| list.get_local_player_index());
        let allow_decal = if template.only_visible_to_owning_player {
            matches!((local_index, owner_index), (Some(local), Some(owner)) if local == owner)
        } else {
            true
        };
        if !allow_decal {
            return;
        }
        for decal in &mut self.grid_decals {
            decal.clear();
            let mut created = RadiusDecal::from_template_with_radius(template, *pos, radius);
            if !created.is_empty() {
                created.set_position(*pos);
                if template.color == 0 {
                    if let (Some(owner), Ok(list)) = (owner_index, ThePlayerList().read()) {
                        if let Some(player) = list.get_player(owner).and_then(|p| p.read().ok()) {
                            created.color = player.get_player_color().to_argb_u32();
                        }
                    }
                }
                *decal = created;
            }
        }
    }

    /// Kill all grid decals
    fn kill_grid_decals(&mut self) {
        for decal in &mut self.grid_decals {
            decal.clear();
        }
    }

    /// Animate grid decals based on current state
    fn animate_grid_decals(&mut self, grid: DynamicShroudGridFrame) {
        // Wave 383: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let center = if let Some(obj_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) {
            if let Ok(obj) = obj_arc.read() {
                *obj.get_position()
            } else {
                return;
            }
        } else {
            return;
        };

        let radius = grid.radius;
        let opacity = grid.opacity;

        let positions = grid_decal_planar_positions(center.x, center.y, radius);
        for (decal, (x, y)) in self.grid_decals.iter_mut().zip(positions) {
            decal.set_position(Coord3D::new(x, y, 0.0));
            decal.set_opacity(opacity);
        }
    }
}

impl UpdateModuleInterface for DynamicShroudClearingRangeUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        // Wave 383: empty dual-world → Forever.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::Forever;
        }

        let config = self
            .module_data
            .read()
            .downcast_ref::<DynamicShroudClearingRangeUpdateModuleData>()
            .expect("Invalid module data")
            .sim_config();
        let current_frame = TheGameLogic::get_frame();
        let effects = self.runtime.update(config, current_frame);

        let object_arc = if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        };

        if effects.create_grid_decals {
            if let Some(obj_arc) = &object_arc {
                if let Ok(obj) = obj_arc.read() {
                    let pos = *obj.get_position();
                    let template = self
                        .module_data
                        .read()
                        .downcast_ref::<DynamicShroudClearingRangeUpdateModuleData>()
                        .expect("Invalid module data")
                        .grid_decal_template
                        .clone();
                    self.create_grid_decals(&template, 100.0, &pos);
                }
            }
        }
        if let Some(grid) = effects.animate_grid_decals {
            self.animate_grid_decals(grid);
        }
        if effects.kill_grid_decals {
            self.kill_grid_decals();
        }
        if let Some(range) = effects.apply_clearing_range {
            if let Some(obj_arc) = &object_arc {
                if let Ok(mut obj) = obj_arc.write() {
                    obj.set_shroud_clearing_range(range);
                }
            }
        }

        UPDATE_SLEEP_NONE
    }
}

impl BehaviorModuleInterface for DynamicShroudClearingRangeUpdate {
    fn get_module_name(&self) -> &'static str {
        "DynamicShroudClearingRangeUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
}

impl Snapshotable for DynamicShroudClearingRangeUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1).map_err(|e| {
            format!(
                "DynamicShroudClearingRangeUpdate xfer version failed: {:?}",
                e
            )
        })?;

        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;

        self.runtime.xfer_fields(xfer)?;

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Glue that exposes DynamicShroudClearingRangeUpdate through the common Module trait.
pub struct DynamicShroudClearingRangeUpdateModule {
    behavior: DynamicShroudClearingRangeUpdate,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl DynamicShroudClearingRangeUpdateModule {
    pub fn new(
        behavior: DynamicShroudClearingRangeUpdate,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut DynamicShroudClearingRangeUpdate {
        &mut self.behavior
    }
}

impl Snapshotable for DynamicShroudClearingRangeUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.behavior.load_post_process()
    }
}

impl Module for DynamicShroudClearingRangeUpdateModule {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}

pub struct DynamicShroudClearingRangeUpdateFactory;
impl DynamicShroudClearingRangeUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(
            DynamicShroudClearingRangeUpdate::new_with_module_data(thing, module_data)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::LegacyModuleData as RealLegacyModuleData;

    #[test]
    fn dynamic_shroud_config_preserves_ini_fields() {
        let mut data = DynamicShroudClearingRangeUpdateModuleData::default();
        RealLegacyModuleData::set_module_tag_name_key(&mut data, 0xCAFE);
        data.shrink_delay = 30;
        data.shrink_time = 45;
        data.grow_delay = 10;
        data.grow_time = 15;
        data.final_vision = 25.0;
        data.change_interval = 3;
        data.grow_interval = 2;
        data.do_spy_sat_fx = true;
        data.grid_decal_template.radius = 12.0;
        data.grid_decal_template.opacity = 0.75;
        data.grid_decal_template.color = 0x11223344;
        data.grid_decal_template.texture_name = AsciiString::from("EXGrid");
        data.grid_decal_template.shadow_type = 0x40;
        data.grid_decal_template.min_opacity = 0.25;
        data.grid_decal_template.max_opacity = 0.9;
        data.grid_decal_template.opacity_throb_time = 90;
        data.grid_decal_template.only_visible_to_owning_player = false;

        let rebuilt =
            DynamicShroudClearingRangeUpdateModuleData::from_config(data.to_config(), 0xBEEF);

        assert_eq!(
            RealLegacyModuleData::get_module_tag_name_key(&rebuilt),
            0xBEEF
        );
        assert_eq!(rebuilt.shrink_delay, 30);
        assert_eq!(rebuilt.shrink_time, 45);
        assert_eq!(rebuilt.grow_delay, 10);
        assert_eq!(rebuilt.grow_time, 15);
        assert_eq!(rebuilt.final_vision, 25.0);
        assert_eq!(rebuilt.change_interval, 3);
        assert_eq!(rebuilt.grow_interval, 2);
        assert!(rebuilt.do_spy_sat_fx);
        assert_eq!(rebuilt.grid_decal_template.radius, 12.0);
        assert_eq!(rebuilt.grid_decal_template.opacity, 0.75);
        assert_eq!(rebuilt.grid_decal_template.color, 0x11223344);
        assert_eq!(rebuilt.grid_decal_template.texture_name.as_str(), "EXGrid");
        assert_eq!(rebuilt.grid_decal_template.shadow_type, 0x40);
        assert_eq!(rebuilt.grid_decal_template.min_opacity, 0.25);
        assert_eq!(rebuilt.grid_decal_template.max_opacity, 0.9);
        assert_eq!(rebuilt.grid_decal_template.opacity_throb_time, 90);
        assert!(!rebuilt.grid_decal_template.only_visible_to_owning_player);
    }
}
