//! LaserUpdate.cpp223–366 supplied owner observations and presentation effects.
use super::*;

use generals_presentation::laser_update::{
    LaserDrawableObservation, LaserExecution, LaserInitialization, LaserObjectObservation,
};

impl LaserUpdate {
    pub fn init_laser_with_services(
        &mut self,
        parent: Option<LaserObjectObservation>,
        target: Option<LaserObjectObservation>,
        start: Option<&Coord3D>,
        end: Option<&Coord3D>,
        bone: String,
        size_delta_frames: i32,
        services: &mut dyn LaserExecution,
    ) -> Result<(), String> {
        let setup = LaserInitialization {
            parent,
            target,
            start: start.copied(),
            end: end.copied(),
            bone,
            size_delta_frames,
        };
        let data = &self.module_data;
        self.state.initialize(self.thing, setup, services, || {
            Self::with_data(data, |start, end, _| (start.to_owned(), end.to_owned()))
        })
    }

    pub fn client_update_with_services(
        &mut self,
        services: &mut dyn LaserExecution,
    ) -> Result<(), String> {
        let data = &self.module_data;
        self.state.tick(services, || Self::with_data(data, |_, _, scalar| scalar))
    }

    pub fn retire_particles_with(
        &mut self,
        destroy: impl FnMut(ParticleSystemId) -> Result<(), String>,
    ) -> Result<(), String> {
        self.state.retire_particles_with(destroy)
    }

    pub fn set_decay_frames_at(&mut self, frames: u32, now: u32) {
        self.state.set_decay_frames_at(frames, now);
    }
}
