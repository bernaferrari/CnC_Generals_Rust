//! W3DTreeDraw - Destructible tree rendering
//!
//! Port of C++ W3DTreeDraw.h
//! Reference: /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/W3DTreeDraw.h
//!
//! C++ parity note: `W3DTreeDraw` only registers terrain trees once. Tree
//! push/topple/sink behavior is owned by the terrain tree buffer path.

use super::draw_module::*;
use crate::common::*;
use crate::helpers::TheGameClient;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead};
use generals_presentation::draw::{TerrainTreeAddRequest, TreeModuleData};
use std::any::Any;

pub use game_engine::common::thing::draw_module_data::W3DTreeDrawModuleData;

/// Extension methods on [`W3DTreeDrawModuleData`] that produce presentation types.
pub trait W3DTreeDrawModuleDataExt {
    /// Freeze the fields used by the terrain tree buffer.
    fn terrain_parameters(&self) -> TreeModuleData;
}

impl W3DTreeDrawModuleDataExt for W3DTreeDrawModuleData {
    fn terrain_parameters(&self) -> TreeModuleData {
        TreeModuleData {
            model_name: self.model_name.to_string(),
            texture_name: self.texture_name.to_string(),
            topple_fx: self.topple_fx.as_ref().map(|value| value.to_string()),
            bounce_fx: self.bounce_fx.as_ref().map(|value| value.to_string()),
            frames_to_move_outward: self.frames_to_move_outward,
            frames_to_move_inward: self.frames_to_move_inward,
            max_outward_movement: self.max_outward_movement,
            darkening: self.darkening,
            initial_velocity_percent: self.initial_velocity_percent,
            initial_accel_percent: self.initial_accel_percent,
            bounce_velocity_percent: self.bounce_velocity_percent,
            minimum_topple_speed: self.minimum_topple_speed,
            kill_when_toppled: self.kill_when_toppled,
            do_topple: self.do_topple,
            sink_frames: self.sink_frames,
            sink_distance: self.sink_distance,
            do_shadow: self.do_shadow,
        }
    }
}


#[derive(Clone, Copy, PartialEq, Eq)]
enum TreeRegistrationOwner {
    Compatibility,
    ReceivingTerrain,
}

pub struct W3DTreeDraw {
    data: ModuleDataHandle,
    drawable_id: u32,
    registration: Option<TreeRegistrationOwner>,
}

impl W3DTreeDraw {
    pub fn new(data: W3DTreeDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }
    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        assert!(data.is::<W3DTreeDrawModuleData>());
        Self {
            data,
            drawable_id: 0,
            registration: None,
        }
    }

    pub fn bind_drawable_id(&mut self, drawable_id: u32) {
        self.drawable_id = drawable_id;
    }

    fn unregister_tree(&mut self) {
        if self.registration.take() != Some(TreeRegistrationOwner::Compatibility)
            || self.drawable_id == INVALID_ID
        {
            return;
        }
        if let Some(client) = TheGameClient::get() {
            client.remove_tree(self.drawable_id);
        }
    }

    pub fn is_tree_added(&self) -> bool {
        self.registration.is_some()
    }

    /// C++ `W3DTreeDraw::reactToTransformChange` (W3DTreeDraw.cpp:107-129).
    /// The request uses the installed pose with no additional scale randomness.
    pub fn react_to_owned_transform(
        &mut self,
        drawable_id: u32,
        position: Coord3D,
        angle: Real,
        scale: Real,
    ) -> Option<TerrainTreeAddRequest> {
        if self.is_tree_added() || (position.x == 0.0 && position.y == 0.0) {
            return None;
        }
        self.registration = Some(TreeRegistrationOwner::ReceivingTerrain);
        let data = self.data.read();
        let parameters = data
            .as_any()
            .downcast_ref::<W3DTreeDrawModuleData>()
            .expect("W3DTreeDraw module data")
            .terrain_parameters();
        Some(TerrainTreeAddRequest {
            drawable_id,
            position,
            angle,
            scale,
            parameters,
        })
    }

    /// C++ `W3DTreeDraw::reactToTransformChange` (W3DTreeDraw.cpp:107-129).
    fn register_tree_at(&mut self, location: Coord3D, scale: Real, angle: Real) {
        if self.is_tree_added() {
            return;
        }
        if location.x == 0.0 && location.y == 0.0 {
            return;
        }
        let Some(client) = TheGameClient::get() else {
            return;
        };
        // C++ sets `m_treeAdded` before `addTree`.
        self.registration = Some(TreeRegistrationOwner::Compatibility);
        let data = self.data.read();
        let data = data.as_any().downcast_ref::<W3DTreeDrawModuleData>().expect("W3DTreeDraw module data");
        client.add_tree(self.drawable_id, &location, scale, angle, 0.0, data);
    }

    fn register_from_current_drawable(&mut self) {
        if self.is_tree_added() {
            return;
        }
        let Some(client) = TheGameClient::get() else {
            return;
        };
        let Some((location, angle, scale)) = client.drawable_pose_for_tree(self.drawable_id) else {
            return;
        };
        self.register_tree_at(location, scale, angle);
    }
}

impl Module for W3DTreeDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_drawable_bound_to_object(&mut self) {}
    fn on_delete(&mut self) {
        self.unregister_tree();
    }
    fn get_module_name_key(&self) -> NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("W3DTreeDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DTreeDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}

impl DrawModule for W3DTreeDraw {
    fn do_draw_module(
        &mut self,
        transform_mtx: &Matrix3D,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        // C++ `doDrawModule` returns immediately. If react never ran, register
        // from the drawable pose (`getScale` == instance scale). Do not use the
        // matrix basis scale; instance scale is no longer in that matrix.
        if self.is_tree_added() {
            return;
        }
        self.register_from_current_drawable();
        if self.is_tree_added() {
            return;
        }
        let (_, rotation, translation) = transform_mtx.to_scale_rotation_translation();
        let (_, _, angle) = rotation.to_euler(glam::EulerRot::XYZ);
        self.register_tree_at(translation, 1.0, angle);
    }

    fn set_shadows_enabled(&mut self, enable: bool) {
        let _ = enable;
    }
    fn release_shadows(&mut self) {}
    fn allocate_shadows(&mut self) {}
    fn set_hidden(&mut self, hidden: bool) {
        let _ = hidden;
    }
    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        let _ = fully_obscured;
    }
    fn react_to_transform_change(
        &mut self,
        _old_mtx: &Matrix3D,
        _old_pos: &Coord3D,
        _old_angle: Real,
    ) {
        // C++ registers here so shrouded trees (no doDrawModule) still enter
        // `TheTerrainRenderObject->addTree` (W3DTreeDraw.cpp:107-129).
        self.register_from_current_drawable();
    }
    fn react_to_geometry_change(&mut self) {}
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructor_matches_cpp_module_defaults() {
        let data = W3DTreeDrawModuleData::new();

        assert_eq!(data.frames_to_move_inward, 1);
        assert_eq!(data.frames_to_move_outward, 1);
        assert_eq!(data.darkening, 0.0);
        assert_eq!(data.max_outward_movement, 1.0);
        assert_eq!(data.initial_velocity_percent, 0.2);
        assert_eq!(data.initial_accel_percent, 0.01);
        assert_eq!(data.bounce_velocity_percent, 0.3);
        assert_eq!(data.minimum_topple_speed, 0.5);
        assert_eq!(data.sink_frames, 10 * LOGICFRAMES_PER_SECOND);
        assert_eq!(data.sink_distance, 20.0);
        assert!(data.kill_when_toppled);
        assert!(!data.do_topple);
        assert!(!data.do_shadow);
    }

    #[test]
    fn hidden_shadow_shroud_and_geometry_hooks_are_noops() {
        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.registration = Some(TreeRegistrationOwner::Compatibility);

        draw.set_hidden(true);
        draw.set_fully_obscured_by_shroud(true);
        draw.set_shadows_enabled(false);
        draw.react_to_geometry_change();

        assert!(draw.is_tree_added());
    }

    #[test]
    fn delete_clears_registration_state() {
        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.registration = Some(TreeRegistrationOwner::Compatibility);

        draw.on_delete();

        assert!(!draw.is_tree_added());
    }

    #[test]
    fn react_to_transform_change_registers_shrouded_tree_without_draw() {
        // C++ W3DTreeDraw::reactToTransformChange (W3DTreeDraw.cpp:107-129)
        // is the addTree path. doDrawModule is a no-op, so shrouded trees
        // that never draw must still register.
        let client = TheGameClient::get().expect("game-client bridge");
        let drawable_id = 0x00EE_7001;
        let location = Coord3D::new(100.0, 200.0, 5.0);
        client.seed_drawable_pose_for_test(drawable_id, location, 0.5);

        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.bind_drawable_id(drawable_id);
        draw.set_fully_obscured_by_shroud(true);
        draw.react_to_transform_change(&Matrix3D::IDENTITY, &Coord3D::ZERO, 0.0);

        assert!(draw.is_tree_added());
        let registered = client
            .get_registered_tree(drawable_id)
            .expect("shrouded tree must register from reactToTransformChange");
        assert_eq!(registered.location, location);
        assert_eq!(registered.angle, 0.5);
        client.remove_tree(drawable_id);
    }

    #[test]
    fn react_at_origin_does_not_register_like_cpp() {
        // C++ W3DTreeDraw.cpp:115-117 skips x==0 && y==0 and leaves m_treeAdded false.
        let client = TheGameClient::get().expect("game-client bridge");
        let drawable_id = 0x00EE_7002;
        client.seed_drawable_pose_for_test(drawable_id, Coord3D::new(0.0, 0.0, 5.0), 0.0);

        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.bind_drawable_id(drawable_id);
        draw.react_to_transform_change(&Matrix3D::IDENTITY, &Coord3D::ZERO, 0.0);

        assert!(!draw.is_tree_added());
        assert!(client.get_registered_tree(drawable_id).is_none());
    }

    #[test]
    fn do_draw_module_still_registers_if_react_never_fired() {
        let client = TheGameClient::get().expect("game-client bridge");
        let drawable_id = 0x00EE_7003;
        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.bind_drawable_id(drawable_id);

        let transform = Matrix3D::from_translation(glam::Vec3::new(11.0, 22.0, 3.0));
        draw.do_draw_module(
            &transform,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );

        assert!(draw.is_tree_added());
        assert!(client.get_registered_tree(drawable_id).is_some());
        client.remove_tree(drawable_id);
    }
}
