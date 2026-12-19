// SwayClientUpdate - client-side sway for trees/props.
// Ported from C++ SwayClientUpdate.cpp/.h.

use gamelogic::drawable::Drawable;
use gamelogic::helpers::{TheGameLogic};
use gamelogic::object::drawable::DrawableArcExt;
use gamelogic::scripting::engine::get_script_engine;
use generals_game_domain::primitives::ObjectID;
use generals_sim::object::ObjectStatusTypes;
use generals_sim::scripting::frame::BreezeInfo;
use game_engine::common::thing::module::{ClientUpdateInterface, Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType};
use glam::Mat4;
use std::any::Any;
use std::f32::consts::PI;
use std::sync::Arc;

pub struct SwayClientUpdateModule {
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
    owner_id: ObjectID,
    cur_value: f32,
    cur_angle: f32,
    cur_delta: f32,
    cur_angle_limit: f32,
    lean_angle: f32,
    cur_version: i16,
    swaying: bool,
}

impl SwayClientUpdateModule {
    /// Binding follows the complete receiving Drawable constructor.
    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.owner_id = owner_id;
    }

    pub fn new_with_module_data(
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        owner_id: ObjectID,
    ) -> Self {
        Self {
            module_name_key,
            module_data,
            owner_id,
            cur_value: 0.0,
            cur_angle: 0.0,
            cur_delta: 0.0,
            cur_angle_limit: 0.0,
            lean_angle: 0.0,
            cur_version: -1,
            swaying: true,
        }
    }

    pub fn stop_sway(&mut self) {
        self.swaying = false;
    }

    /// Owner-explicit client update for a receiving `Drawable` (`Drawable.cpp:1152-1156`,
    /// `SwayClientUpdate.cpp:77-109`). Pre-rotates `instance_matrix` by the breeze delta.
    pub fn client_update_for_drawable(
        &mut self,
        is_visible: bool,
        is_burned: bool,
        instance_matrix: &mut Mat4,
    ) -> bool {
        if !self.swaying {
            return false;
        }
        let Some(info) = current_breeze_info() else {
            return false;
        };
        if info.breeze_version != self.cur_version {
            self.update_sway(&info);
        } else if !is_visible {
            return false;
        }

        self.cur_value += self.cur_delta;
        if self.cur_value > 2.0 * PI {
            self.cur_value -= 2.0 * PI;
        }

        let cosine = self.cur_value.cos();
        let target_angle = cosine * self.cur_angle_limit + self.lean_angle;
        let delta_angle = target_angle - self.cur_angle;

        *instance_matrix =
            Mat4::from_rotation_x(-delta_angle * info.direction_vec[0]) * *instance_matrix;
        *instance_matrix =
            Mat4::from_rotation_y(delta_angle * info.direction_vec[1]) * *instance_matrix;

        self.cur_angle = target_angle;

        if is_burned {
            self.stop_sway();
        }
        true
    }

    pub fn client_update(&mut self) {
        if !self.swaying {
            return;
        }

        let Some(info) = current_breeze_info() else {
            return;
        };

        let Some(object) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return;
        };
        let Ok(obj_guard) = object.read() else {
            return;
        };
        let Some(drawable) = obj_guard.get_drawable() else {
            return;
        };

        if info.breeze_version != self.cur_version {
            self.update_sway(&info);
        } else if drawable
            .read()
            .ok()
            .map(|guard| !guard.is_visible())
            .unwrap_or(true)
        {
            return;
        }

        self.cur_value += self.cur_delta;
        if self.cur_value > 2.0 * PI {
            self.cur_value -= 2.0 * PI;
        }

        let cosine = self.cur_value.cos();
        let target_angle = cosine * self.cur_angle_limit + self.lean_angle;
        let delta_angle = target_angle - self.cur_angle;

        let mut xfrm = drawable.get_instance_matrix();
        xfrm = Mat4::from_rotation_x(-delta_angle * info.direction_vec[0]) * xfrm;
        xfrm = Mat4::from_rotation_y(delta_angle * info.direction_vec[1]) * xfrm;
        drawable.set_instance_matrix(Some(&xfrm));

        self.cur_angle = target_angle;

        if obj_guard.test_status(ObjectStatusTypes::Burned) {
            self.stop_sway();
        }
    }

    fn update_sway(&mut self, info: &BreezeInfo) {
        // C++ SwayClientUpdate.cpp:60-68 — randomness==0 still zeros cur_value
        // but continues to recompute angle-limit/delta/lean and stores version.
        if info.randomness == 0.0 {
            self.cur_value = 0.0;
        }

        let delta = info.randomness * 0.5;
        self.cur_angle_limit =
            info.intensity * gamelogic::system::engine_stores::active_services().client_random_value_real(1.0 - delta, 1.0 + delta);

        let period = info.breeze_period.max(1) as f32;
        self.cur_delta =
            (2.0 * PI / period) * gamelogic::system::engine_stores::active_services().client_random_value_real(1.0 - delta, 1.0 + delta);
        self.lean_angle = info.lean * gamelogic::system::engine_stores::active_services().client_random_value_real(1.0 - delta, 1.0 + delta);
        self.cur_version = info.breeze_version;
    }
}

impl Module for SwayClientUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("SwayClientUpdate")
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_client_update_interface(&mut self) -> Option<&mut dyn ClientUpdateInterface> {
        Some(self)
    }
}

impl ClientUpdateInterface for SwayClientUpdateModule {
    fn client_update(&mut self) -> bool {
        SwayClientUpdateModule::client_update(self);
        true
    }
}

use gamelogic::object::draw::drawable_archive::DrawableContinuation;
use generals_presentation::drawable_state::{DrawableModuleState, SwayUpdateState};

impl DrawableContinuation for SwayClientUpdateModule {
    fn capture(&self) -> Result<DrawableModuleState, String> {
        Ok(DrawableModuleState::Sway(SwayUpdateState {
            cur_value: self.cur_value,
            cur_angle: self.cur_angle,
            cur_delta: self.cur_delta,
            cur_angle_limit: self.cur_angle_limit,
            lean_angle: self.lean_angle,
            cur_version: self.cur_version,
            swaying: self.swaying,
        }))
    }

    fn restore(&mut self, state: &DrawableModuleState) -> Result<(), String> {
        let DrawableModuleState::Sway(state) = state else {
            return Err("expected sway continuation".to_owned());
        };
        self.cur_value = state.cur_value;
        self.cur_angle = state.cur_angle;
        self.cur_delta = state.cur_delta;
        self.cur_angle_limit = state.cur_angle_limit;
        self.lean_angle = state.lean_angle;
        self.cur_version = state.cur_version;
        self.swaying = state.swaying;
        Ok(())
    }
}

fn current_breeze_info() -> Option<BreezeInfo> {
    let engine = get_script_engine();
    let guard = engine.read().ok()?;
    guard.as_ref().map(|engine| engine.get_breeze_info())
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::thing::module::BaseModuleData;

    #[test]
    fn sway_client_update_exposes_typed_client_update_interface() {
        let module_data = ModuleDataHandle::new(BaseModuleData::new());
        let mut module = SwayClientUpdateModule::new_with_module_data(11, module_data, 22);

        assert!(module.get_client_update_interface().is_some());
    }
}
