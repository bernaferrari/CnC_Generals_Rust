use super::draw_module::*;
use super::w3d_model_draw::*;
use crate::common::*;
use crate::player::ThePlayerList;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::rts::{SCIENCE_INVALID, ScienceType, get_science_store};
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, TimeOfDay};
use generals_presentation::draw::{ReceivingSciencePlayer, science_model_is_hidden};
use std::any::Any;

pub use game_engine::common::thing::draw_module_data::W3DScienceModelDrawModuleData;

pub struct W3DScienceModelDraw {
    data: ModuleDataHandle,
    base: W3DModelDraw,
    // Runtime receiving observation, rebound before the actual draw; not Xfer state.
    receiving_hidden: Option<bool>,
}
impl W3DScienceModelDraw {
    pub fn new(data: W3DScienceModelDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }
    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        assert!(data.is::<W3DScienceModelDrawModuleData>());
        Self {
            base: W3DModelDraw::new_with_module_data(data.clone()),
            data,
            receiving_hidden: None,
        }
    }
    /// Last frozen receiving decision; applying hidden remains a draw-phase effect.
    pub fn receiving_science_hidden(&self) -> Option<bool> {
        self.receiving_hidden
    }
    pub fn bind_receiving_science_player(
        &mut self,
        player: Option<&ReceivingSciencePlayer>,
    ) -> Result<(), &'static str> {
        // C++ rejects invalid data before it queries any local player.
        let required_science = self.data.read().as_any().downcast_ref::<W3DScienceModelDrawModuleData>().expect("W3DScienceModelDraw module data").required_science;
        let hidden = if required_science == SCIENCE_INVALID {
            true
        } else {
            player
                .ok_or("valid authored science requires its receiving local player")?
                .should_hide(required_science)
        };
        self.receiving_hidden = Some(hidden);
        Ok(())
    }
    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.base.bind_owner_id(owner_id);
    }
}
impl Module for W3DScienceModelDraw {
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
            "W3DScienceModelDraw",
        )
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DScienceModelDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}
impl DrawModule for W3DScienceModelDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DScienceModelDraw::bind_owner_id(self, owner_id);
    }

    fn on_drawable_bound_to_object_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        drawable: &ModelDrawContext,
    ) -> bool {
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
        let hidden = match self.receiving_hidden {
            Some(hidden) => hidden,
            None => {
                let required_science = self.data.read().as_any()
                    .downcast_ref::<W3DScienceModelDrawModuleData>()
                    .expect("W3DScienceModelDraw module data").required_science;
                leftover_science_model_should_hide(required_science)
            }
        };
        if hidden {
            DrawModule::set_hidden(self, true);
            return;
        }
        self.base
            .do_draw_module_for_owner(transform_mtx, driver, time);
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
super::drawable_archive::delegate_model_continuation!(W3DScienceModelDraw);

/// C++ `W3DScienceModelDraw::doDrawModule` hide gate.
/// Invalid science or an active local player lacking it hides the mesh.
/// Observers (inactive local player) still draw. Missing leftover player list
/// fails open so observers/headless keep drawing.
pub fn leftover_science_model_should_hide(science: ScienceType) -> bool {
    if science == SCIENCE_INVALID {
        return true;
    }
    let __player_list_arc = ThePlayerList();
        __player_list_arc.read()
        .ok()
        .and_then(|list| list.get_local_player().cloned())
        .and_then(|player| {
            player.read().ok().map(|player| {
                science_model_is_hidden(science, player.is_player_active(), || {
                    player.has_science(science)
                })
            })
        })
        .unwrap_or(false)
}

/// Leftover INI `RequiredScience` for a live presentation template.
pub fn leftover_science_model_data(template_name: &str) -> Option<ModuleDataHandle> {
    if template_name.is_empty() {
        return None;
    }
    let Ok(guard) = game_engine::common::thing::get_thing_factory() else {
        return None;
    };
    let factory = guard.as_ref()?;
    let template = factory.find_effective_template(template_name)?;
    for entry in template.get_draw_module_info().iter() {
        if entry.data.is::<W3DScienceModelDrawModuleData>() {
            return Some(entry.data.clone());
        }
    }
    None
}

/// Leftover-tick `W3DScienceModelDraw::doDrawModule` hide residual for live host.
pub fn tick_live_host_science_model_hide(
    template_name: &str,
    data: Option<&ModuleDataHandle>,
) -> bool {
    let module_data = data
        .cloned()
        .or_else(|| leftover_science_model_data(template_name))
        .unwrap_or_else(|| ModuleDataHandle::new(W3DScienceModelDrawModuleData::new()));
    let required_science = module_data.read().as_any().downcast_ref::<W3DScienceModelDrawModuleData>().expect("W3DScienceModelDraw module data").required_science;
    let hide = leftover_science_model_should_hide(required_science);
    let mut draw = W3DScienceModelDraw::new_with_module_data(module_data);
    // This unbound hide probe has no receiving View. Science/model draws do
    // not consume camera freeze; vehicle draw entrypoints require real facts.
    draw.do_draw_module(
        &Matrix3D::IDENTITY,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    hide
}
