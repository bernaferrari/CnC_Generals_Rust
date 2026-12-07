//! Receiving client update kernel for C++ LaserUpdate.
use crate::drawable_state::LaserUpdateState;
use glam::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct LaserObjectObservation {
    pub position: Vec3,
    pub drawable: Option<u32>,
    pub visible_to_local_player: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct LaserDrawableObservation {
    pub position: Vec3,
    pub effectively_dead: bool,
    pub bone_position: Option<Vec3>,
}

/// The receiving client supplies actual drawable/particle operations. No
/// callback chooses an active client or substitutes a synthetic effect ID.
pub trait LaserExecution {
    fn frame(&self) -> u32;
    fn drawable(&self, id: u32, bone: &str) -> Result<Option<LaserDrawableObservation>, String>;
    fn create_particle(&mut self, name: &str) -> Result<Option<u32>, String>;
    fn position_particle(&mut self, id: u32, position: &Vec3) -> Result<(), String>;
    fn position_owner(&mut self, id: u32, position: &Vec3) -> Result<(), String>;
    fn destroy_owner(&mut self, id: u32) -> Result<(), String>;
}

/// Initial geometry given to the installed client update.
pub struct LaserInitialization {
    pub parent: Option<LaserObjectObservation>,
    pub target: Option<LaserObjectObservation>,
    pub start: Option<Vec3>,
    pub end: Option<Vec3>,
    pub bone: String,
    pub size_delta_frames: i32,
}

impl LaserUpdateState {
    pub fn initialize(
        &mut self,
        owner: u32,
        setup: LaserInitialization,
        services: &mut dyn LaserExecution,
        particle_names: impl FnOnce() -> (String, String),
    ) -> Result<(), String> {
        let LaserInitialization {
            parent,
            target,
            start,
            end,
            bone,
            size_delta_frames,
        } = setup;
        self.set_size_delta_at(size_delta_frames, services.frame());
        self.parent_bone_name = bone;
        if let Some(parent) = parent {
            if let Some(drawable) = parent.drawable {
                self.parent_id = Some(drawable);
            }
            self.update_start_with_services(services)?;
        } else if let Some(start) = start {
            self.start_pos = start.to_array();
        } else {
            services.destroy_owner(owner)?;
            return Ok(());
        }
        if let Some(target) = target.filter(|_| end.is_none()) {
            if let Some(drawable) = target.drawable {
                self.target_id = Some(drawable);
            }
            self.end_pos = target.position.to_array();
        } else if let Some(end) = end {
            self.end_pos = end.to_array();
        } else {
            services.destroy_owner(owner)?;
            return Ok(());
        }
        if self.particle_system_id.is_none()
            && parent.is_none_or(|parent| parent.visible_to_local_player)
        {
            let (particle, target_particle) = particle_names();
            if !particle.is_empty() {
                self.particle_system_id = services.create_particle(&particle)?;
            }
            if !target_particle.is_empty() {
                self.target_particle_system_id = services.create_particle(&target_particle)?;
            }
        }
        if let Some(id) = self.particle_system_id {
            services.position_particle(id, &Vec3::from_array(self.start_pos))?;
        }
        if let Some(id) = self.target_particle_system_id {
            services.position_particle(id, &Vec3::from_array(self.end_pos))?;
        }
        let position = parent.map(|parent| parent.position).unwrap_or_else(|| {
            (Vec3::from_array(self.start_pos) + Vec3::from_array(self.end_pos)) * 0.5
        });
        services.position_owner(owner, &position)?;
        self.dirty = true;
        Ok(())
    }

    pub fn tick(
        &mut self,
        services: &mut dyn LaserExecution,
        punch_through_scalar: impl FnOnce() -> f32,
    ) -> Result<(), String> {
        self.update_start_with_services(services)?;
        self.update_end_with_services(services, punch_through_scalar)?;
        self.update_width_at(services.frame());
        Ok(())
    }
    /// Destruction needs only the receiving particle owner, not RNG or target queries.
    pub fn retire_particles_with(
        &mut self,
        mut destroy: impl FnMut(u32) -> Result<(), String>,
    ) -> Result<(), String> {
        if let Some(id) = self.particle_system_id {
            destroy(id)?;
            self.particle_system_id = None;
        }
        if let Some(id) = self.target_particle_system_id {
            destroy(id)?;
            self.target_particle_system_id = None;
        }
        Ok(())
    }
    pub fn set_decay_frames_at(&mut self, frames: u32, now: u32) {
        if frames > 0 {
            self.decaying = true;
            self.decay_start_frame = now;
            self.decay_finish_frame = now.wrapping_add(frames);
            self.current_width_scalar = 1.0;
        }
    }
    fn set_size_delta_at(&mut self, delta: i32, now: u32) {
        if delta > 0 {
            self.widening = true;
            self.widen_start_frame = now;
            self.widen_finish_frame = now.wrapping_add(delta as u32);
            self.current_width_scalar = 0.0;
        } else if delta < 0 {
            self.decaying = true;
            self.decay_start_frame = now;
            self.decay_finish_frame = now.wrapping_add(delta.unsigned_abs());
            self.current_width_scalar = 1.0;
        }
    }
    fn update_width_at(&mut self, now: u32) {
        if self.decaying {
            self.current_width_scalar = 1.0
                - now.wrapping_sub(self.decay_start_frame) as f32
                    / self.decay_finish_frame.wrapping_sub(self.decay_start_frame) as f32;
            self.dirty = true;
            if self.current_width_scalar <= 0.0 {
                self.current_width_scalar = 0.0;
            }
        } else if self.widening {
            self.current_width_scalar = now.wrapping_sub(self.widen_start_frame) as f32
                / self.widen_finish_frame.wrapping_sub(self.widen_start_frame) as f32;
            self.dirty = true;
            if self.current_width_scalar >= 1.0 {
                self.current_width_scalar = 1.0;
                self.widening = false;
            }
        }
    }
    fn update_start_with_services(&mut self, services: &dyn LaserExecution) -> Result<(), String> {
        let Some(id) = self.parent_id else {
            return Ok(());
        };
        let Some(parent) = services.drawable(id, &self.parent_bone_name)? else {
            return Ok(());
        };
        let previous = self.start_pos;
        if self.parent_bone_name.is_empty() {
            self.start_pos = parent.position.to_array();
        } else if let Some(bone) = parent.bone_position {
            self.start_pos = bone.to_array();
        } else {
            self.start_pos = parent.position.to_array();
            return Ok(());
        }
        if self.start_pos != previous {
            self.dirty = true;
        }
        Ok(())
    }
    fn update_end_with_services(
        &mut self,
        services: &dyn LaserExecution,
        punch_through_scalar: impl FnOnce() -> f32,
    ) -> Result<(), String> {
        let Some(id) = self.target_id else {
            return Ok(());
        };
        let previous = self.end_pos;
        match services.drawable(id, "")? {
            Some(target) if !target.effectively_dead => self.end_pos = target.position.to_array(),
            _ => {
                let punch_through_scalar = punch_through_scalar();
                if punch_through_scalar > 0.0 {
                    let start = Vec3::from_array(self.start_pos);
                    let end = Vec3::from_array(self.end_pos);
                    self.end_pos = (start + (end - start) * punch_through_scalar).to_array();
                }
                self.target_id = None;
            }
        }
        if self.end_pos != previous {
            self.dirty = true;
        }
        Ok(())
    }
}
