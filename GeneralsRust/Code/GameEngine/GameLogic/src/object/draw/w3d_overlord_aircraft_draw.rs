use super::draw_module::*;
use super::w3d_model_draw::*;
use crate::common::*;
use crate::drawable::Drawable as DrawableTrait;
use crate::object::drawable::DrawableArcExt;
use crate::object::drawable::TintStatus;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, TimeOfDay};
use std::any::Any;

#[derive(Debug, Clone, Default)]
pub struct W3DOverlordAircraftDrawModuleData {
    pub base: W3DModelDrawModuleData,
}
impl W3DOverlordAircraftDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DModelDrawModuleData::new(),
        }
    }
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.base.parse_from_ini(ini)
    }
}
impl ModuleData for W3DOverlordAircraftDrawModuleData {
    fn get_minimum_required_game_lod(
        &self,
    ) -> game_engine::common::thing::module::StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}
impl DrawModuleData for W3DOverlordAircraftDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}
impl Snapshotable for W3DOverlordAircraftDrawModuleData {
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

pub struct W3DOverlordAircraftDraw {
    data: ModuleDataHandle,
    base: W3DModelDraw,
    owner_id: Option<ObjectID>,
}
impl W3DOverlordAircraftDraw {
    pub fn new(data: W3DOverlordAircraftDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }
    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        Self {
            base: W3DModelDraw::new_with_module_data(data.clone()),
            data,
            owner_id: None,
        }
    }
    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.owner_id = Some(owner_id);
        self.base.bind_owner_id(owner_id);
    }

    pub fn owner_id(&self) -> Option<ObjectID> {
        self.owner_id.or_else(|| self.base.owner_id())
    }
}
impl Module for W3DOverlordAircraftDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_object_created(&mut self) {
        self.base.on_object_created();
    }
    fn on_drawable_bound_to_object(&mut self) {
        self.base.on_drawable_bound_to_object();
    }
    fn preload_assets(&mut self, time_of_day: TimeOfDay) {
        self.base.preload_assets(time_of_day);
    }
    fn on_delete(&mut self) {
        self.base.on_delete();
    }
    fn get_module_name_key(&self) -> NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(
            "W3DOverlordAircraftDraw",
        )
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DOverlordAircraftDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}
impl DrawModule for W3DOverlordAircraftDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DOverlordAircraftDraw::bind_owner_id(self, owner_id);
    }

    fn on_drawable_bound_to_object_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        drawable: &ModelDrawContext,
    ) -> bool {
        self.owner_id = Some(binding.owner_id);
        let handled = self
            .base
            .on_drawable_bound_to_object_with_context(binding, drawable);
        handled
    }

    fn do_draw_module(
        &mut self,
        transform_mtx: &Matrix3D,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        self.do_draw_module_for_owner(transform_mtx, None, time);
    }

    fn do_draw_module_for_owner(
        &mut self,
        transform_mtx: &Matrix3D,
        driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        self.base
            .do_draw_module_for_owner(transform_mtx, driver, time);
        if let Some(owner_id) = self.owner_id() {
            super::overlord_rider::draw_overlord_rider(owner_id, time);
        }
    }

    fn set_shadows_enabled(&mut self, enable: bool) {
        self.base.set_shadows_enabled(enable);
    }
    fn release_shadows(&mut self) {
        self.base.release_shadows();
    }
    fn allocate_shadows(&mut self) {
        self.base.allocate_shadows();
    }
    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        self.base.set_fully_obscured_by_shroud(fully_obscured);
    }
    fn set_hidden(&mut self, hidden: bool) {
        DrawModule::set_hidden(&mut self.base, hidden);
        if let Some(owner_id) = self.owner_id() {
            super::overlord_rider::set_overlord_rider_hidden(owner_id, hidden);
        }
    }

    fn is_visible(&self) -> bool {
        self.base.is_visible()
    }
    fn react_to_transform_change(
        &mut self,
        old_mtx: &Matrix3D,
        old_pos: &Coord3D,
        old_angle: Real,
    ) {
        self.base
            .react_to_transform_change(old_mtx, old_pos, old_angle);
    }
    fn react_to_geometry_change(&mut self) {
        self.base.react_to_geometry_change();
    }
    fn get_object_draw_interface(&self) -> Option<&dyn ObjectDrawInterface> {
        Some(&self.base)
    }
    fn get_object_draw_interface_mut(&mut self) -> Option<&mut dyn ObjectDrawInterface> {
        Some(&mut self.base)
    }
}
super::drawable_archive::delegate_model_continuation!(W3DOverlordAircraftDraw);

impl Snapshotable for W3DOverlordAircraftDraw {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let current_version: XferVersion = 1;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)
            .map_err(|e| e.to_string())?;
        self.base.xfer(xfer)
    }
    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::name_key_generator::NameKeyGenerator;

    #[test]
    fn bind_owner_id_sets_wrapper_owner() {
        let mut draw = W3DOverlordAircraftDraw::new(W3DOverlordAircraftDrawModuleData::new());
        draw.bind_owner_id(77);
        assert_eq!(draw.owner_id(), Some(77));
    }

    #[test]
    fn module_name_key_is_overlord_aircraft_draw() {
        let draw = W3DOverlordAircraftDraw::new(W3DOverlordAircraftDrawModuleData::new());
        assert_eq!(
            draw.get_module_name_key(),
            NameKeyGenerator::name_to_key("W3DOverlordAircraftDraw")
        );
    }

    #[test]
    fn do_draw_module_invokes_rider_path_from_container_draw() {
        let mut draw = W3DOverlordAircraftDraw::new(W3DOverlordAircraftDrawModuleData::new());
        draw.bind_owner_id(77);
        draw.do_draw_module(
            &Matrix3D::IDENTITY,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );
        draw.set_hidden(true);
    }
}
