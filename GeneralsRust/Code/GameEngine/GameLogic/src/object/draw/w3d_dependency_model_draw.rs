use super::draw_module::*;
use super::w3d_model_draw::*;
use crate::common::*;
use crate::helpers::TheGameLogic;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType, TimeOfDay};
use std::any::Any;
use std::sync::{Arc, RwLock};

pub(crate) use game_engine::common::thing::draw_module_data::W3DDependencyModelDrawModuleData;

pub struct W3DDependencyModelDraw {
    data: ModuleDataHandle,
    base: W3DModelDraw,
    dependency_cleared: bool,
}
impl W3DDependencyModelDraw {
    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        Self {
            base: W3DModelDraw::new_with_module_data(data.clone()),
            data,
            dependency_cleared: false,
        }
    }
    pub(crate) fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.base.bind_owner_id(owner_id);
    }
    fn adjusted_transform(&self, transform_mtx: &Matrix3D) -> Matrix3D {
        let Some(owner_id) = self.base.owner_id() else {
            return *transform_mtx;
        };
        return *transform_mtx;
    }
}
impl Module for W3DDependencyModelDraw {
    fn validate_initialization(&self) -> Result<(), String> {
        validate_draw_data::<W3DDependencyModelDrawModuleData>(&self.data)
    }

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
            "W3DDependencyModelDraw",
        )
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DDependencyModelDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}
impl DrawModule for W3DDependencyModelDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DDependencyModelDraw::bind_owner_id(self, owner_id);
    }

    fn on_drawable_bound_to_object_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        drawable: &ModelDrawContext,
    ) -> bool {

        self
            .base
            .on_drawable_bound_to_object_with_context(binding, drawable)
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

impl ObjectDrawInterface for W3DDependencyModelDraw {
    fn native_state_particle_count(&self) -> usize {
        self.base.native_state_particle_count()
    }
    fn set_native_particle_visibility(
        &mut self,
        hidden: bool,
        fully_obscured: bool,
        receiver: &mut dyn ClientParticleStateRuntime,
    ) {
        self.base
            .set_native_particle_visibility(hidden, fully_obscured, receiver);
    }
    fn retire_native_state_particles(&mut self, receiver: &mut dyn ClientParticleStateRuntime) {
        self.base.retire_native_state_particles(receiver);
    }

    fn prepare_state_particles_with_receiver(
        &mut self,
        context: &NativeStateParticleContext,
        receiver: &mut dyn ClientParticleStateRuntime,
    ) -> Result<NativeStateParticlePreparation, String> {
        self.base
            .prepare_state_particles_with_receiver(context, receiver)
    }

    fn update_particle_bones_with_receiver(
        &mut self,
        receiver: &mut dyn ClientParticleBoneRuntime,
    ) -> bool {
        self.base.update_particle_bones_with_receiver(receiver)
    }

    fn get_pristine_bone_positions(
        &self,
        condition: &ModelConditionFlags,
        bone_name_prefix: &str,
        start_index: i32,
        positions: &mut [Coord3D],
        transforms: &mut [Matrix3D],
        max_bones: usize,
    ) -> usize {
        self.base.get_pristine_bone_positions(
            condition,
            bone_name_prefix,
            start_index,
            positions,
            transforms,
            max_bones,
        )
    }

    fn notify_draw_module_dependency_cleared(&mut self) {
        self.dependency_cleared = true;
    }
    fn replace_indicator_color_with_context(&mut self, color: i32, drawable: &ModelDrawContext) {
        self.base
            .replace_indicator_color_with_context(color, drawable);
    }
    fn replace_indicator_color(&mut self, color: i32) {
        self.base.replace_indicator_color(color);
    }
}
use super::drawable_archive::DrawableContinuation;
use generals_presentation::drawable_state::DrawableModuleState;

impl DrawableContinuation for W3DDependencyModelDraw {
    fn capture(&self) -> Result<DrawableModuleState, String> {
        Ok(DrawableModuleState::DependencyModel {
            model: self.base.capture_model_draw_state()?,
            dependency_cleared: self.dependency_cleared,
        })
    }

    fn restore(&mut self, state: &DrawableModuleState) -> Result<(), String> {
        let DrawableModuleState::DependencyModel { model, dependency_cleared } = state else {
            return Err("expected dependency model draw continuation".to_owned());
        };
        self.base.restore_model_draw_state(model);
        self.dependency_cleared = *dependency_cleared;
        Ok(())
    }
}
