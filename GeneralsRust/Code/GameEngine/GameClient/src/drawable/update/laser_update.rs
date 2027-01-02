// LaserUpdate - Handles laser update processing for render purposes and game control
// Author: Kris Morness, July 2002
// Ported to Rust

use gamelogic::helpers::{TheGameClient, TheGameLogic, TheParticleSystemManager};
use gamelogic::object::drawable::DrawableArcExt;
use gamelogic::player::ThePlayerList;
use gamelogic::prelude::*;
use game_engine::common::thing::module::{
    LaserUpdateInterface, Module, ModuleDataHandle,
    ModuleDataRead, NameKeyType,
};
use std::sync::Arc;

pub use game_engine::common::thing::client_update_data::LaserUpdateModuleData;

#[path = "laser_owned.rs"]
mod owned;
use generals_presentation::laser_update::LaserObjectObservation;

#[derive(Debug)]
pub struct LaserUpdate {
    thing: ThingId,
    module_data: ModuleDataHandle,
    state: LaserUpdateState,
}

/// Module wrapper for LaserUpdate client-update behavior.
pub struct LaserUpdateModule {
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
    update: LaserUpdate,
}

impl LaserUpdateModule {
    pub fn new_with_module_data(
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        owner: Option<ThingId>,
    ) -> Self {
        assert!(
            module_data.is::<LaserUpdateModuleData>(),
            "invalid LaserUpdate module data"
        );
        let update = LaserUpdate::with_module_data(owner.unwrap_or(0), module_data.clone());
        Self {
            module_name_key,
            module_data,
            update,
        }
    }

    pub fn requires_owned_particle_retirement(&self) -> bool {
        self.update.state.particle_system_id.is_some()
            || self.update.state.target_particle_system_id.is_some()
    }
    pub fn bind_owned_drawable(&mut self, owner: ThingId) {
        self.update.thing = owner;
    }
    pub fn tracked_drawables(&self) -> (Option<DrawableId>, Option<DrawableId>, &str) {
        (
            self.update.state.parent_id,
            self.update.state.target_id,
            &self.update.state.parent_bone_name,
        )
    }
    pub fn update_mut(&mut self) -> &mut LaserUpdate {
        &mut self.update
    }
}

impl Module for LaserUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("LaserUpdate")
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_laser_update_interface(&mut self) -> Option<&mut dyn LaserUpdateInterface> {
        Some(self)
    }
}

impl LaserUpdateInterface for LaserUpdateModule {
    fn is_dirty(&self) -> bool {
        self.update.is_dirty()
    }

    fn set_dirty(&mut self, dirty: bool) {
        self.update.set_dirty(dirty);
    }

    fn get_start_pos(&self) -> [f32; 3] {
        self.update.get_start_pos().to_array()
    }

    fn get_end_pos(&self) -> [f32; 3] {
        self.update.get_end_pos().to_array()
    }

    fn get_width_scale(&self) -> f32 {
        self.update.get_width_scale()
    }

}

use gamelogic::object::draw::drawable_archive::DrawableContinuation;
use generals_presentation::drawable_state::{DrawableModuleState, LaserUpdateState};

impl DrawableContinuation for LaserUpdateModule {
    fn capture(&self) -> Result<DrawableModuleState, String> {
        Ok(DrawableModuleState::Laser(Self::normalize_saved_ids(self.update.state.clone())))
    }

    fn restore(&mut self, state: &DrawableModuleState) -> Result<(), String> {
        let DrawableModuleState::Laser(state) = state else {
            return Err("expected laser continuation".to_owned());
        };
        self.update.state = Self::normalize_saved_ids(state.clone());
        Ok(())
    }
}

impl LaserUpdateModule {
    fn normalize_saved_ids(mut state: LaserUpdateState) -> LaserUpdateState {
        state.particle_system_id = state.particle_system_id.filter(|&id| id != 0);
        state.target_particle_system_id = state.target_particle_system_id.filter(|&id| id != 0);
        state.parent_id = state.parent_id.filter(|&id| id != 0);
        state.target_id = state.target_id.filter(|&id| id != 0);
        state
    }
}

impl LaserUpdate {
    pub fn new(thing: ThingId, module_data: LaserUpdateModuleData) -> Self {
        Self::with_module_data(thing, ModuleDataHandle::new(module_data))
    }

    pub fn with_module_data(thing: ThingId, module_data: ModuleDataHandle) -> Self {
        Self {
            thing,
            module_data,
            state: LaserUpdateState::default(),
        }
    }

    fn with_data<R>(data: &ModuleDataHandle, f: impl FnOnce(&str, &str, f32) -> R) -> R {
        let data = data.read();
        let data = data
            .as_any()
            .downcast_ref::<LaserUpdateModuleData>()
            .expect("invalid LaserUpdate module data");
        f(
            &data.particle_system_name,
            &data.target_particle_system_name,
            data.punch_through_scalar,
        )
    }

    pub fn is_dirty(&self) -> bool {
        self.state.dirty
    }

    pub fn set_dirty(&mut self, dirty: bool) {
        self.state.dirty = dirty;
    }

    pub fn get_start_pos(&self) -> Coord3D {
        Coord3D::from_array(self.state.start_pos)
    }

    pub fn get_end_pos(&self) -> Coord3D {
        Coord3D::from_array(self.state.end_pos)
    }

    pub fn get_width_scale(&self) -> Real {
        self.state.current_width_scalar
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_presentation::laser_update::{LaserDrawableObservation, LaserExecution};
    use std::collections::HashMap;

    struct TestLaserExecution {
        frame: u32,
        drawables: HashMap<(u32, String), LaserDrawableObservation>,
        owner_positions: HashMap<u32, Coord3D>,
        next_particle: u32,
    }

    impl TestLaserExecution {
        fn new(frame: u32) -> Self {
            Self {
                frame,
                drawables: HashMap::new(),
                owner_positions: HashMap::new(),
                next_particle: 100,
            }
        }

        fn observe_drawable(&mut self, id: u32, position: Coord3D) {
            self.drawables.insert(
                (id, String::new()),
                LaserDrawableObservation {
                    position,
                    effectively_dead: false,
                    bone_position: None,
                },
            );
        }
    }

    impl LaserExecution for TestLaserExecution {
        fn frame(&self) -> u32 {
            self.frame
        }

        fn drawable(
            &self,
            id: u32,
            bone: &str,
        ) -> Result<Option<LaserDrawableObservation>, String> {
            Ok(self.drawables.get(&(id, bone.to_owned())).copied())
        }

        fn create_particle(&mut self, _name: &str) -> Result<Option<u32>, String> {
            let id = self.next_particle;
            self.next_particle += 1;
            Ok(Some(id))
        }

        fn position_particle(&mut self, _id: u32, _position: &Coord3D) -> Result<(), String> {
            Ok(())
        }

        fn position_owner(&mut self, id: u32, position: &Coord3D) -> Result<(), String> {
            self.owner_positions.insert(id, *position);
            Ok(())
        }

        fn destroy_owner(&mut self, _id: u32) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn laser_update_start_position_tracks_parent_drawable_id() {
        let drawable_id = 0x0100_0001;
        let parent_position = Coord3D::new(12.0, -4.0, 7.5);
        let mut services = TestLaserExecution::new(10);
        services.observe_drawable(drawable_id, parent_position);

        let mut update = LaserUpdate::new(99, LaserUpdateModuleData::default());
        update.state.start_pos = Coord3D::new(0.0, 0.0, 0.0).to_array();
        update.state.parent_id = Some(drawable_id);
        update.state.dirty = false;

        update.client_update_with_services(&mut services).unwrap();

        assert_eq!(update.get_start_pos(), parent_position);
        assert!(update.state.dirty);
    }

    #[test]
    fn laser_update_end_position_tracks_target_drawable_id() {
        let drawable_id = 0x0100_0002;
        let target_position = Coord3D::new(-8.0, 3.25, 11.0);
        let mut services = TestLaserExecution::new(10);
        services.observe_drawable(drawable_id, target_position);

        let mut update = LaserUpdate::new(99, LaserUpdateModuleData::default());
        update.state.end_pos = Coord3D::new(0.0, 0.0, 0.0).to_array();
        update.state.target_id = Some(drawable_id);
        update.state.dirty = false;

        update.client_update_with_services(&mut services).unwrap();

        assert_eq!(update.get_end_pos(), target_position);
        assert_eq!(update.state.target_id, Some(drawable_id));
        assert!(update.state.dirty);
    }

    #[test]
    fn laser_update_missing_target_drawable_clears_id_and_punches_through() {
        let drawable_id = 0x0100_0003;
        let mut services = TestLaserExecution::new(10);

        let mut data = LaserUpdateModuleData::default();
        data.punch_through_scalar = 2.0;
        let mut update = LaserUpdate::new(99, data);
        update.state.start_pos = Coord3D::new(1.0, 2.0, 3.0).to_array();
        update.state.end_pos = Coord3D::new(4.0, 6.0, 3.0).to_array();
        update.state.target_id = Some(drawable_id);
        update.state.dirty = false;

        update.client_update_with_services(&mut services).unwrap();

        assert_eq!(update.state.target_id, None);
        assert_eq!(update.get_end_pos(), Coord3D::new(7.0, 10.0, 3.0));
        assert!(update.state.dirty);
    }

    #[test]
    fn laser_update_exposes_typed_laser_update_interface() {
        let module_data = ModuleDataHandle::new(LaserUpdateModuleData::default());
        let mut module = LaserUpdateModule::new_with_module_data(11, module_data, Some(22));

        assert!(module.get_laser_update_interface().is_some());
    }

    #[test]
    fn init_laser_parentless_sets_drawable_to_midpoint() {
        let drawable_id = 0x0100_0004;
        let mut services = TestLaserExecution::new(10);

        let mut update = LaserUpdate::new(drawable_id, LaserUpdateModuleData::default());
        let start = Coord3D::new(0.0, 0.0, 0.0);
        let end = Coord3D::new(10.0, 4.0, 2.0);
        update
            .init_laser_with_services(
                None,
                None,
                Some(&start),
                Some(&end),
                String::new(),
                0,
                &mut services,
            )
            .unwrap();

        assert_eq!(
            services.owner_positions.get(&drawable_id),
            Some(&Coord3D::new(5.0, 2.0, 1.0))
        );
    }

    #[test]
    fn init_laser_does_not_recreate_existing_particle_ids() {
        let mut data = LaserUpdateModuleData::default();
        data.particle_system_name = "Muzzle".to_string();
        data.target_particle_system_name = "Target".to_string();
        let mut update = LaserUpdate::new(1, data);
        update.state.particle_system_id = Some(42);
        update.state.target_particle_system_id = Some(43);
        let start = Coord3D::new(1.0, 2.0, 3.0);
        let end = Coord3D::new(4.0, 5.0, 6.0);
        let mut services = TestLaserExecution::new(10);
        update
            .init_laser_with_services(
                None,
                None,
                Some(&start),
                Some(&end),
                String::new(),
                0,
                &mut services,
            )
            .unwrap();
        assert_eq!(update.state.particle_system_id, Some(42));
        assert_eq!(update.state.target_particle_system_id, Some(43));
    }

    #[test]
    fn set_decay_frames_starts_width_decay() {
        let mut update = LaserUpdate::new(1, LaserUpdateModuleData::default());
        update.set_decay_frames_at(60, 0);
        assert!(update.state.decaying);
        assert_eq!(update.state.current_width_scalar, 1.0);
        assert_eq!(update.state.decay_finish_frame, update.state.decay_start_frame + 60);
    }

}
