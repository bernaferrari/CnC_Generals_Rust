//! DynamicShroudClearingRangeUpdate - Rust conversion of C++ DynamicShroudClearingRangeUpdate
//!
//! Changes the object's shroud clearing range over time with grow/sustain/shrink phases.
//! Used for spy satellite and similar revealing effects.
//! Author: Graham Smallwood, August 2002 (C++ version)
//! Rust conversion: 2025

use crate::common::{
    AsciiString, Coord3D, CoordOrigin, ModuleData, ObjectID, RadiusDecal, RadiusDecalTemplate,
    Real, UnsignedInt,
};
use crate::helpers::TheGameLogic;
use crate::modules::{
    BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime, UPDATE_SLEEP_NONE,
};
use crate::object::Object as GameObject;
use crate::player::ThePlayerList;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    DynamicShroudClearingRangeUpdateConfig, Module, NameKeyType,
};
pub use generals_sim::object::dynamic_shroud_clearing_range_update::DynamicShroudClearingRangeUpdateModuleData;
use generals_sim::object::dynamic_shroud::{
    grid_decal_planar_positions, DynamicShroudGridFrame, DynamicShroudRuntime, GRID_FX_DECAL_COUNT,
};
use std::sync::{Arc, RwLock, Weak};

/// Wave 383: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub use generals_sim::object::dynamic_shroud::DynamicShroudState as DSCRUState;

impl ModuleData for DynamicShroudClearingRangeUpdateModuleData {
    fn get_dynamic_shroud_clearing_range_update_config(
        &self,
    ) -> Option<DynamicShroudClearingRangeUpdateConfig> {
        Some(self.to_config())
    }
}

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
                            created.set_player_color(player.get_player_color());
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
    use game_engine::common::thing::module::ModuleData as EngineModuleData;

    #[test]
    fn dynamic_shroud_config_preserves_ini_fields() {
        let mut data = DynamicShroudClearingRangeUpdateModuleData::default();
        EngineModuleData::set_module_tag_name_key(&mut data, 0xCAFE);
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
            EngineModuleData::get_module_tag_name_key(&rebuilt),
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
