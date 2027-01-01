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

/// Compatibility ingress only; the canonical algorithm above also serves the
/// explicitly supplied client backend. When `visual_port` is `Some`, drawable
/// reads, positioning, and destruction route through `ClientDrawableVisualPort`.
pub(super) struct AmbientLaserExecution<'a> {
    pub(super) visual_port: Option<&'a dyn generals_presentation::client_ports::ClientDrawableVisualPort>,
}

impl AmbientLaserExecution<'_> {
    pub(super) const fn ambient() -> Self {
        Self { visual_port: None }
    }
}

impl LaserExecution for AmbientLaserExecution<'_> {
    fn frame(&self) -> u32 {
        TheGameLogic::get_frame()
    }
    fn drawable(
        &self,
        id: DrawableId,
        bone: &str,
    ) -> Result<Option<LaserDrawableObservation>, String> {
        if let Some(port) = self.visual_port {
            return port.laser_drawable_observation(id, bone);
        }
        let Some(drawable) = TheGameClient::get().and_then(|client| client.get_drawable_arc(id))
        else {
            return Ok(None);
        };
        let drawable = drawable.read().map_err(|_| "laser drawable poisoned")?;
        let effectively_dead = drawable
            .get_object()
            .and_then(|object| {
                object
                    .read()
                    .ok()
                    .map(|object| object.is_effectively_dead())
            })
            .unwrap_or(false);
        let bone_position = if bone.is_empty() {
            None
        } else {
            drawable
                .get_current_worldspace_client_bone_positions(bone)
                .map(|matrix| Coord3D::new(matrix.w_axis.x, matrix.w_axis.y, matrix.w_axis.z))
        };
        Ok(Some(LaserDrawableObservation {
            position: drawable.get_position(),
            effectively_dead,
            bone_position,
        }))
    }
    fn create_particle(&mut self, name: &str) -> Result<Option<ParticleSystemId>, String> {
        Ok(TheParticleSystemManager::get()
            .and_then(|manager| manager.create_particle_system(Some(name))))
    }
    fn position_particle(
        &mut self,
        id: ParticleSystemId,
        position: &Coord3D,
    ) -> Result<(), String> {
        if let Some(manager) = TheParticleSystemManager::get() {
            manager.set_particle_system_position(id, position);
        }
        Ok(())
    }
    fn position_owner(&mut self, id: ThingId, position: &Coord3D) -> Result<(), String> {
        if let Some(port) = self.visual_port {
            if id != 0 {
                port.set_drawable_position(id, position);
            }
            if let Some(drawable_id) = port.object_drawable_id(id) {
                port.set_drawable_position(drawable_id, position);
            }
            return Ok(());
        }
        if let Some(client) = TheGameClient::get() {
            if id != 0 {
                client.set_drawable_position(id, position);
            }
            let _ = gamelogic::object::registry::OBJECT_REGISTRY.with_object(id, |object| {
                if let Some(drawable) = object.get_drawable() {
                    client.set_drawable_position(drawable.get_id(), position);
                }
            });
        }
        Ok(())
    }
    fn destroy_owner(&mut self, id: ThingId) -> Result<(), String> {
        if id != 0 {
            if let Some(port) = self.visual_port {
                port.destroy_drawable(id);
            } else if let Some(client) = TheGameClient::get() {
                client.destroy_drawable(id);
            }
        }
        Ok(())
    }
}

pub(super) fn object_observation(object: &Object) -> LaserObjectObservation {
    let __player_list_arc = ThePlayerList();
        let local = __player_list_arc.read()
        .ok()
        .map(|players| players.get_local_player_index())
        .unwrap_or(-1);
    LaserObjectObservation {
        position: *object.get_position(),
        drawable: object.get_drawable().map(|drawable| drawable.get_id()),
        visible_to_local_player: (object.get_shrouded_status(local) as u8)
            <= ObjectShroudStatus::PartialClear as u8,
    }
}
