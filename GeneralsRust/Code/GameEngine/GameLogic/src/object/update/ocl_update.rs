// OCLUpdate - Update spits out an OCL on a timer
// Author: Graham Smallwood, August 2002
// Ported to Rust

use crate::common::{Bool, Color, DisabledMaskType, ObjectID, ObjectStatusTypes, UnsignedInt};
use crate::helpers::{
    TheGameLogic, TheObjectCreationListStore, TheTerrainLogic, game_logic_random_value,
};
use crate::modules::{
    OCLUpdateInterface, UPDATE_SLEEP_NONE, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object;
use crate::object_creation_list::live_creation_context;
use crate::player::PlayerArcExt;
use game_engine::common::ini::INI;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, Object as ModuleObject, OclUpdateControlInterface,
    Thing as ModuleThing,
};
use log::warn;
use std::any::Any;
use std::sync::Arc;

pub use generals_sim::object::ocl_update::{FactionOCLInfo, OCLUpdateModuleData};

#[derive(Debug, Clone)]
pub struct OCLUpdate {
    object_id: ObjectID,
    module_data: ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
    next_creation_frame: UnsignedInt,
    timer_started_frame: UnsignedInt,
    is_faction_neutral: Bool,
    current_player_color: Color,
}

impl OCLUpdate {
    pub fn new(object_id: ObjectID, module_data: ModuleDataHandle) -> Self {
        Self {
            object_id,
            module_data,
            next_call_frame_and_phase: 0,
            next_creation_frame: 0,
            timer_started_frame: 0,
            is_faction_neutral: true,
            current_player_color: Color::default(),
        }
    }

    pub fn tick(&mut self) -> UpdateSleepTime {
        let Some(object_arc) = TheGameLogic::find_object_by_id(self.object_id) else {
            return UPDATE_SLEEP_NONE;
        };
        let Ok(object) = object_arc.read() else {
            return UPDATE_SLEEP_NONE;
        };

        if object.is_disabled() {
            self.next_creation_frame = self.next_creation_frame.saturating_add(1);
            return UPDATE_SLEEP_NONE;
        }

        let (is_faction_triggered, is_create_at_edge, faction_ocl, default_ocl) = {
            let guard = self.module_data.read();
            let data = guard.as_any().downcast_ref::<OCLUpdateModuleData>().expect("invalid OCLUpdate data");
            (data.is_faction_triggered, data.is_create_at_edge, data.faction_ocl.clone(), data.ocl.clone())
        };

        if is_faction_triggered {
            let player = object.get_controlling_player();
            if self.is_faction_neutral {
                if let Some(player_arc) = player.as_ref() {
                    if let Ok(player_guard) = player_arc.read() {
                        if player_guard.is_playable_side() {
                            self.current_player_color = player_guard.get_player_color();
                            self.is_faction_neutral = false;
                            self.set_next_creation_frame();
                        }
                    }
                }
            } else {
                let mut should_reset = false;
                match player.as_ref() {
                    Some(player_arc) => {
                        if let Ok(player_guard) = player_arc.read() {
                            if !player_guard.is_playable_side() {
                                self.is_faction_neutral = true;
                            } else if player_guard.get_player_color() != self.current_player_color {
                                self.current_player_color = player_guard.get_player_color();
                                should_reset = true;
                            }
                        }
                    }
                    None => {
                        self.is_faction_neutral = true;
                    }
                }
                if should_reset {
                    self.set_next_creation_frame();
                }
            }

            if self.is_faction_neutral {
                return UPDATE_SLEEP_NONE;
            }
        }

        if self.should_create(&object) {
            if self.next_creation_frame == 0 {
                self.set_next_creation_frame();
                return UPDATE_SLEEP_NONE;
            }

            self.set_next_creation_frame();

            let creation_coord = if is_create_at_edge {
                TheTerrainLogic::get()
                    .map(|terrain| terrain.find_closest_edge_point(object.get_position()))
                    .unwrap_or(*object.get_position())
            } else {
                *object.get_position()
            };

            if is_faction_triggered {
                let Some(player_arc) = object.get_controlling_player() else {
                    return UPDATE_SLEEP_NONE;
                };
                let Some(player_template) = player_arc.get_player_template() else {
                    return UPDATE_SLEEP_NONE;
                };
                let faction_name = player_template.get_side();
                for info in &faction_ocl {
                    if faction_name == info.faction_name {
                        if let Some(ocl_name) = info.ocl.as_deref() {
                            if let Some(ocl) =
                                TheObjectCreationListStore::find_object_creation_list(ocl_name)
                            {
                                let ctx = live_creation_context();
                                let _ = ocl.create_with_angle(
                                    &ctx,
                                    Some(&object),
                                    &creation_coord,
                                    object.get_position(),
                                    object.get_orientation(),
                                    0,
                                );
                            } else {
                                warn!("OCLUpdate: unresolved faction OCL '{}'", ocl_name);
                            }
                        }
                        break;
                    }
                }
            } else if let Some(ocl_name) = default_ocl.as_deref() {
                if let Some(ocl) = TheObjectCreationListStore::find_object_creation_list(ocl_name) {
                    let ctx = live_creation_context();
                    let _ = ocl.create_with_angle(
                        &ctx,
                        Some(&object),
                        &creation_coord,
                        object.get_position(),
                        object.get_orientation(),
                        0,
                    );
                } else {
                    warn!("OCLUpdate: unresolved OCL '{}'", ocl_name);
                }
            }
        }

        UPDATE_SLEEP_NONE
    }

    pub fn reset_timer(&mut self) {
        self.set_next_creation_frame();
    }

    fn should_create(&self, object: &Object) -> Bool {
        if TheGameLogic::get_frame() < self.next_creation_frame {
            return false;
        }
        if object.test_status(ObjectStatusTypes::UnderConstruction) {
            return false;
        }
        true
    }

    fn set_next_creation_frame(&mut self) {
        let (min, max) = {
            let guard = self.module_data.read();
            let data = guard.as_any().downcast_ref::<OCLUpdateModuleData>().expect("invalid OCLUpdate data");
            (data.min_delay, data.max_delay)
        };
        let delay = game_logic_random_value(min, max);
        let now = TheGameLogic::get_frame();
        self.timer_started_frame = now;
        self.next_creation_frame = now.saturating_add(delay);
    }

    pub fn get_countdown_percent(&self) -> f32 {
        if self.next_creation_frame <= self.timer_started_frame {
            return 0.0;
        }
        let now = TheGameLogic::get_frame();
        if now >= self.next_creation_frame {
            return 1.0;
        }
        let remaining = self.next_creation_frame - now;
        let total = self.next_creation_frame - self.timer_started_frame;
        1.0 - (remaining as f32 / total as f32)
    }

    pub fn get_remaining_frames(&self) -> UnsignedInt {
        let now = TheGameLogic::get_frame();
        self.next_creation_frame.wrapping_sub(now)
    }

}

fn pack_color(color: Color) -> i32 {
    let packed = ((color.a as u32) << 24)
        | ((color.b as u32) << 16)
        | ((color.g as u32) << 8)
        | color.r as u32;
    packed as i32
}

fn unpack_color(packed: i32) -> Color {
    let packed = packed as u32;
    Color {
        r: (packed & 0xFF) as u8,
        g: ((packed >> 8) & 0xFF) as u8,
        b: ((packed >> 16) & 0xFF) as u8,
        a: ((packed >> 24) & 0xFF) as u8,
    }
}


impl UpdateModuleInterface for OCLUpdate {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.tick())
    }

    /// C++ OCLUpdate.h:62 `getDisabledTypesToProcess() = DISABLEDMASK_ALL`:
    /// the update keeps running while the object is disabled so tick() can
    /// push `next_creation_frame` forward each frame, freezing the remaining
    /// delay instead of firing immediately on re-enable.
    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        DisabledMaskType::all()
    }
}

impl OCLUpdateInterface for OCLUpdate {
    fn reset_timer(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.reset_timer();
        Ok(())
    }

    fn get_remaining_frames(&self) -> Option<UnsignedInt> {
        Some(self.get_remaining_frames())
    }

    fn get_countdown_percent(&self) -> Option<f32> {
        Some(self.get_countdown_percent())
    }
}

/// Module wrapper for OCLUpdate update behavior.
pub struct OCLUpdateModule {
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
    update: OCLUpdate,
}

impl OCLUpdateModule {
    pub fn new(
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        owner_id: ObjectID,
    ) -> Self {
        let update = OCLUpdate::new(owner_id, module_data.clone());
        Self {
            module_name_key,
            module_data,
            update,
        }
    }

    pub fn update(&mut self) -> UpdateSleepTime {
        self.update.tick()
    }

    pub fn reset_timer(&mut self) {
        self.update.reset_timer();
    }

    pub fn remaining_frames(&mut self) -> UnsignedInt {
        self.ensure_timer_initialized();
        self.update.get_remaining_frames()
    }

    pub fn countdown_percent(&mut self) -> f32 {
        self.ensure_timer_initialized();
        self.update.get_countdown_percent()
    }

    fn ensure_timer_initialized(&mut self) {
        if self.update.next_creation_frame != 0 {
            return;
        }
        let Some(object_arc) = TheGameLogic::find_object_by_id(self.update.object_id) else {
            return;
        };
        let Ok(object) = object_arc.read() else {
            return;
        };
        if object.test_status(ObjectStatusTypes::UnderConstruction) {
            return;
        }
        self.update.set_next_creation_frame();
    }
}


impl Module for OCLUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_ocl_update_control_interface(&mut self) -> Option<&mut dyn OclUpdateControlInterface> {
        Some(self)
    }

    /// C++ `DynamicInterfaceCast(UPDATE)`: the wrapped `OCLUpdate` answers the
    /// update query; its `update()` is `tick()`, matching the previous
    /// type-test dispatch exactly.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(&mut self.update)
    }

    /// Sleepy-update subset: exposes the inner update's
    /// `get_disabled_types_to_process` (DISABLEDMASK_ALL in C++) to the
    /// scheduler so the module keeps ticking while its object is disabled.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(&mut self.update)
    }
}

impl OclUpdateControlInterface for OCLUpdateModule {
    fn reset_timer(&mut self) {
        OCLUpdateModule::reset_timer(self);
    }

    fn tick_ocl_update(&mut self) {
        let _ = OCLUpdateModule::update(self);
    }

    fn remaining_frames(&mut self) -> u32 {
        OCLUpdateModule::remaining_frames(self)
    }

    fn countdown_percent(&mut self) -> f32 {
        OCLUpdateModule::countdown_percent(self)
    }
}

pub fn ocl_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = OCLUpdateModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse OCLUpdate module data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

pub fn ocl_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    assert!(module_data.is::<OCLUpdateModuleData>(), "OCLUpdateModuleData expected");
    let owner_id = thing
        .as_object()
        .map(ModuleObject::get_object_id)
        .unwrap_or(crate::common::INVALID_ID);
    let module_name_key = NameKeyGenerator::name_to_key("OCLUpdate");
    Box::new(OCLUpdateModule::new(
        module_name_key,
        module_data,
        owner_id,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_module_data_has_no_ocl_references() {
        let data = OCLUpdateModuleData::default();
        assert!(data.ocl.is_none());
        assert!(data.faction_ocl.is_empty());
        assert_eq!(data.min_delay, 0);
        assert_eq!(data.max_delay, 0);
        assert!(!data.is_create_at_edge);
        assert!(!data.is_faction_triggered);
    }

    #[test]
    fn runtime_ocl_lookup_keeps_missing_reference_none() {
        assert!(
            TheObjectCreationListStore::find_object_creation_list(
                "OCL___UNIT_TEST_MISSING_REFERENCE"
            )
            .is_none()
        );
        assert!(
            TheObjectCreationListStore::find_object_creation_list(
                "OCL___UNIT_TEST_MISSING_FACTION"
            )
            .is_none()
        );
    }
}
