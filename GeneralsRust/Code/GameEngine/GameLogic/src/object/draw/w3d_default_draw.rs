use super::draw_module::*;
use crate::common::*;
use game_engine::common::thing::module::{Module, NameKeyType, TimeOfDay};
use std::any::Any;

pub(crate) use game_engine::common::thing::draw_module_data::W3DDefaultDrawModuleData;

pub struct W3DDefaultDraw {
    data: game_engine::common::thing::module::ModuleDataHandle,
    owner_id: Option<ObjectID>,
    shadows_enabled: bool,
    fully_obscured_by_shroud: bool,
}

impl W3DDefaultDraw {

    pub fn new_with_module_data(data: game_engine::common::thing::module::ModuleDataHandle) -> Self {
        Self {
            data,
            owner_id: None,
            shadows_enabled: true,
            fully_obscured_by_shroud: false,
        }
    }

    pub(crate) fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.owner_id = Some(owner_id);
    }
}

impl Module for W3DDefaultDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_object_created(&mut self) {}
    fn on_drawable_bound_to_object(&mut self) {}
    fn preload_assets(&mut self, _time_of_day: TimeOfDay) {}
    fn on_delete(&mut self) {}
    fn get_module_name_key(&self) -> NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("W3DDefaultDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DDefaultDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }
    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.data)
    }
}

impl DrawModule for W3DDefaultDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DDefaultDraw::bind_owner_id(self, owner_id);
    }

    fn do_draw_module(
        &mut self,
        _transform_mtx: &Matrix3D,
        _time: &crate::helpers::DrawTimeObservation,
    ) {
        // Normal C++ builds compile out LOAD_TEST_ASSETS, so this returns.
    }
    fn set_shadows_enabled(&mut self, enable: bool) {
        self.shadows_enabled = enable;
    }
    fn release_shadows(&mut self) {}
    fn allocate_shadows(&mut self) {}
    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        self.fully_obscured_by_shroud = fully_obscured;
    }
    fn set_hidden(&mut self, hidden: bool) {
        let _ = hidden;
    }
    fn is_visible(&self) -> bool {
        true
    }
    fn react_to_transform_change(
        &mut self,
        _old_mtx: &Matrix3D,
        _old_pos: &Coord3D,
        _old_angle: Real,
    ) {
    }
    fn react_to_geometry_change(&mut self) {}
}
