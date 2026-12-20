use generals_presentation::draw::TerrainPropAddRequest;
use super::draw_module::*;
use crate::common::*;
use crate::helpers::{TheGameLogic, TheTerrainVisual};
use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, TimeOfDay};
use std::any::Any;

pub use game_engine::common::thing::draw_module_data::W3DPropDrawModuleData;

pub struct W3DPropDraw {
    data: ModuleDataHandle,
    owner_id: Option<ObjectID>,
    prop_added: bool,
}
impl W3DPropDraw {
    pub fn new(data: W3DPropDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }
    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        assert!(data.is::<W3DPropDrawModuleData>());
        Self {
            data,
            owner_id: None,
            prop_added: false,
        }
    }
    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.owner_id = Some(owner_id);
    }

    fn current_drawable_pose(&self) -> Option<(Coord3D, Real, Real)> {
        let owner_id = self.owner_id?;
        let owner = TheGameLogic::find_object_by_id(owner_id)?;
        let owner_guard = owner.read().ok()?;
        let position = *owner_guard.get_position();
        let orientation = owner_guard.get_orientation();
        let scale = owner_guard
            .get_drawable()
            .and_then(|drawable| drawable.read().ok().map(|guard| guard.get_instance_scale()))
            .unwrap_or(1.0);
        Some((position, orientation, scale))
    }

    pub fn react_to_current_transform(
        &mut self,
        position: Coord3D,
        orientation: Real,
        scale: Real,
    ) {
        let Some(drawable_id) = self.owner_id else {
            if position.x != 0.0 || position.y != 0.0 {
                self.prop_added = true;
            }
            return;
        };
        if self
            .react_to_owned_transform(drawable_id, position, orientation, scale)
            .is_none()
        {
            return;
        }
        if let Some(visual) = TheTerrainVisual::get() {
            visual.add_prop(
                drawable_id,
                position,
                orientation,
                scale,
                self.data.read().as_any().downcast_ref::<W3DPropDrawModuleData>().expect("W3DPropDraw module data").model_name.as_str(),
            );
        }
    }

    /// Build the one-shot insertion for the calling Drawable's own terrain
    /// receiver, without looking up or publishing an active world.
    pub fn react_to_owned_transform(
        &mut self,
        drawable_id: ObjectID,
        position: Coord3D,
        orientation: Real,
        scale: Real,
    ) -> Option<TerrainPropAddRequest> {
        if self.prop_added || (position.x == 0.0 && position.y == 0.0) {
            return None;
        }
        self.prop_added = true;
        let data = self.data.read();
        let data = data.as_any().downcast_ref::<W3DPropDrawModuleData>().expect("W3DPropDraw module data");
        if data.model_name.is_empty() {
            return None;
        }
        Some(TerrainPropAddRequest {
            drawable_id,
            location: position,
            orientation,
            scale,
            model_name: data.model_name.as_str().to_owned(),
        })
    }

    pub fn prop_added(&self) -> bool {
        self.prop_added
    }
}
impl Module for W3DPropDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_object_created(&mut self) {}
    fn on_drawable_bound_to_object(&mut self) {}
    fn preload_assets(&mut self, _time_of_day: TimeOfDay) {}
    fn on_delete(&mut self) {}
    fn get_module_name_key(&self) -> NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("W3DPropDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DPropDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}
impl DrawModule for W3DPropDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DPropDraw::bind_owner_id(self, owner_id);
    }

    fn do_draw_module(
        &mut self,
        _transform_mtx: &Matrix3D,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        // C++ W3DPropDraw::doDrawModule returns immediately.  The terrain prop is
        // inserted once from reactToTransformChange instead.
    }
    fn set_shadows_enabled(&mut self, _enable: bool) {}
    fn release_shadows(&mut self) {}
    fn allocate_shadows(&mut self) {}
    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        let _ = fully_obscured;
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
        let (position, orientation, scale) = self
            .current_drawable_pose()
            .unwrap_or((*_old_pos, _old_angle, 1.0));
        self.react_to_current_transform(position, orientation, scale);
    }
    fn react_to_geometry_change(&mut self) {}
}
