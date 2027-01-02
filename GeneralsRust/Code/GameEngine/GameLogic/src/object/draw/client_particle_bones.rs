//! Borrowed native particle and bone operations for one receiving Drawable.
//!
//! `ClientParticleBoneRuntime`, `NativeStateParticlePreparation`, and
//! `InstalledStateParticleRow` moved to `generals_presentation::draw` under
//! hq-z1ahpj.1 (re-exported below). `NativeStateParticleContext` and
//! `ClientParticleStateRuntime` stay here — they bind `ModelConditionFlags`
//! and `NameKeyGenerator`, which presentation cannot see.

use crate::common::{Coord3D, Matrix3D};

pub(crate) use generals_presentation::draw::ClientParticleBoneRuntime;
pub(crate) use generals_presentation::draw::InstalledStateParticleRow;
pub(crate) use generals_presentation::draw::NativeStateParticlePreparation;

/// Inputs admitted at the actual receiving Draw phase, distinct from logic time.
#[derive(Debug, Clone, Copy)]
pub struct NativeStateParticleContext {
    pub conditions: crate::common::ModelConditionFlags,
    pub instance_scale: f32,
    pub state_particles: bool,
    pub drawable_id: u32,
    pub hidden: bool,
    pub fully_obscured: bool,
    pub creation_frame: u32,
}

/// Selected static-model state/emitter operations on explicit receiving owners.
pub trait ClientParticleStateRuntime {
    /// Original NAMEKEY phase, supplied by the same receiving content namespace.
    fn name_to_key(&mut self, name: &str) -> game_engine::common::name_key_generator::NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(name)
    }
    fn standard_public_bones(&self) -> Vec<String>;
    fn pristine_bone(
        &mut self,
        model: &str,
        scale: f32,
        pose_frame: i32,
        name: &str,
    ) -> Option<(i32, Matrix3D)>;
    fn sub_object_names(&mut self, model: &str) -> Vec<String>;
    fn destroy_particle_system(&mut self, id: u32);
    fn set_particle_system_running(&mut self, id: u32, running: bool);
    fn create_particle_system(
        &mut self,
        template: &str,
        creation_frame: u32,
    ) -> Result<Option<u32>, String>;
    fn model_space_bone(&mut self, model: &str, bone: &str) -> Option<(i32, Matrix3D)>;
    /// Position/rotation, attach to Drawable, saveable=false, then hidden stop.
    fn configure_particle_system(
        &mut self,
        id: u32,
        drawable_id: u32,
        bone_index: i32,
        local: &Matrix3D,
        hidden: bool,
    );
    fn particle_system_exists(&self, id: u32) -> bool;
    fn follow_particle_bone(
        &mut self,
        id: u32,
        position: &Coord3D,
        z_rotation: f32,
        world: &Matrix3D,
    );
}
