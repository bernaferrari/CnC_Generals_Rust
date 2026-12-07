//! Adapter for tests that exercise the legacy GameLogic particle interface.
use super::*;
use game_engine::common::name_key_generator::NameKeyGenerator;
use glam::{Mat3, Mat4 as GlamMat4};

std::thread_local! {
    static TEST_PARTICLE_SLOT: std::cell::RefCell<Option<ParticleSystemManager>> =
        std::cell::RefCell::new(None);
}

pub fn with_particle_system_slot_mut<R>(
    f: impl FnOnce(&mut Option<ParticleSystemManager>) -> R,
) -> Result<R, ParticleSystemError> {
    Ok(TEST_PARTICLE_SLOT.with(|slot| f(&mut slot.borrow_mut())))
}

#[derive(Debug)]
struct ParticleSystemManagerBridge;

impl ParticleSystemManagerBridge {
    fn to_point3(pos: &glam::Vec3) -> Vec3 {
        Vec3::new(pos.x, pos.y, pos.z)
    }

    fn to_coord3(pos: Vec3) -> glam::Vec3 {
        glam::Vec3::new(pos.x, pos.y, pos.z)
    }

    fn mat4_to_matrix3(matrix: &GlamMat4) -> Mat3 {
        let cols = matrix.to_cols_array();
        let data = [
            cols[0], cols[1], cols[2], cols[4], cols[5], cols[6], cols[8], cols[9], cols[10],
        ];
        Mat3::from_cols_array(&data)
    }

    fn map_emission_volume_type_back(
        value: EmissionVolumeType,
    ) -> generals_game_domain::primitives::EmissionVolumeType {
        match value {
            EmissionVolumeType::Sphere => generals_game_domain::primitives::EmissionVolumeType::Sphere,
            EmissionVolumeType::Cylinder => generals_game_domain::primitives::EmissionVolumeType::Cylinder,
            _ => generals_game_domain::primitives::EmissionVolumeType::None,
        }
    }
}

impl gamelogic::common::types::ParticleSystemManagerInterface for ParticleSystemManagerBridge {
    fn find_template(&self, name: &str) -> Option<generals_game_domain::primitives::ParticleSystemTemplateId> {
        let Ok(manager_guard) = get_particle_system_manager() else {
            return None;
        };
        let manager = manager_guard.as_ref()?;
        let template = manager.find_template(name)?;
        let id = NameKeyGenerator::name_to_key(template.name());
        if let Ok(mut map) = manager.template_id_map.lock() {
            map.insert(id, template.name().to_string());
        }
        Some(id)
    }

    fn create_particle_system(
        &self,
        template_id: generals_game_domain::primitives::ParticleSystemTemplateId,
    ) -> Option<generals_game_domain::primitives::ParticleSystemId> {
        let Ok(mut manager_guard) = get_particle_system_manager_mut() else {
            return None;
        };
        let manager = manager_guard.as_mut()?;
        let name = manager.template_id_map.lock().ok()?.get(&template_id).cloned()?;
        let template = manager.find_template(&name)?;
        manager.create_particle_system(&template, true).ok()
    }

    fn create_attached_particle_system_id(
        &self,
        template_id: generals_game_domain::primitives::ParticleSystemTemplateId,
        object_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<generals_game_domain::primitives::ParticleSystemId> {
        let Ok(mut manager_guard) = get_particle_system_manager_mut() else {
            return None;
        };
        let manager = manager_guard.as_mut()?;
        let name = manager.template_id_map.lock().ok()?.get(&template_id).cloned()?;
        let template = manager.find_template(&name)?;
        manager
            .create_attached_particle_system(&template, object_id, true)
            .ok()
    }

    fn find_particle_system(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
    ) -> Option<Box<dyn std::any::Any>> {
        let Ok(manager_guard) = get_particle_system_manager() else {
            return None;
        };
        let manager = manager_guard.as_ref()?;
        if manager.find_particle_system(system_id).is_some() {
            return Some(Box::new(system_id));
        }
        None
    }

    fn set_particle_system_position(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        position: &glam::Vec3,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_position(Self::to_point3(position));
                }
            }
        }
    }

    fn get_particle_system_position(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
    ) -> Option<glam::Vec3> {
        let manager_guard = get_particle_system_manager().ok()?;
        let manager = manager_guard.as_ref()?;
        manager
            .find_particle_system(system_id)
            .map(|system| Self::to_coord3(system.position()))
    }

    fn attach_particle_system_to_object(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        object_id: generals_game_domain::primitives::ObjectID,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.attach_to_object(object_id);
                }
            }
        }
    }

    fn attach_particle_system_to_drawable(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        drawable_id: generals_game_domain::primitives::ObjectID,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.attach_to_drawable(DrawableId(drawable_id));
                }
            }
        }
    }

    fn set_particle_system_transform(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        transform: &glam::Mat4,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_local_transform(Self::mat4_to_matrix3(transform));
                }
            }
        }
    }

    fn destroy_particle_system(&self, system_id: generals_game_domain::primitives::ParticleSystemId) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                manager.destroy_particle_system(system_id);
            }
        }
    }

    fn get_particle_system_emission_volume_type(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
    ) -> Option<generals_game_domain::primitives::EmissionVolumeType> {
        let manager_guard = get_particle_system_manager().ok()?;
        let manager = manager_guard.as_ref()?;
        manager.find_particle_system(system_id).map(|system| {
            let value = system.get_emission_volume_type();
            Self::map_emission_volume_type_back(value)
        })
    }

    fn set_particle_system_emission_volume_sphere_radius(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        radius: generals_game_domain::primitives::Real,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_emission_volume_sphere_radius(radius);
                }
            }
        }
    }

    fn set_particle_system_emission_volume_cylinder_radius(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        radius: generals_game_domain::primitives::Real,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_emission_volume_cylinder_radius(radius);
                }
            }
        }
    }

    fn start_particle_system(&self, system_id: generals_game_domain::primitives::ParticleSystemId) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.start();
                }
            }
        }
    }

    fn stop_particle_system(&self, system_id: generals_game_domain::primitives::ParticleSystemId) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.stop();
                }
            }
        }
    }

    fn set_particle_system_saveable(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        saveable: bool,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_saveable(saveable);
                }
            }
        }
    }

    fn rotate_particle_system_local_transform_z(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        angle: generals_game_domain::primitives::Real,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.rotate_local_transform_z(angle);
                }
            }
        }
    }

    fn set_particle_system_skip_parent_xfrm(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        enable: bool,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_skip_parent_xfrm(enable);
                }
            }
        }
    }

    fn tint_particle_system_all_colors(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        color: generals_game_domain::primitives::Color,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.tint_all_colors([
                        color.r as f32 / 255.0,
                        color.g as f32 / 255.0,
                        color.b as f32 / 255.0,
                    ]);
                }
            }
        }
    }

    fn set_particle_system_velocity_multiplier(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        multiplier: &glam::Vec3,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_velocity_multiplier(Vec3::new(
                        multiplier.x,
                        multiplier.y,
                        multiplier.z,
                    ));
                }
            }
        }
    }

    fn set_particle_system_burst_count_multiplier(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        multiplier: generals_game_domain::primitives::Real,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_burst_count_multiplier(multiplier);
                }
            }
        }
    }

    fn set_particle_system_size_multiplier(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        multiplier: generals_game_domain::primitives::Real,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_size_multiplier(multiplier);
                }
            }
        }
    }

    fn trigger_particle_system(&self, system_id: generals_game_domain::primitives::ParticleSystemId) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.trigger();
                }
            }
        }
    }

    fn destroy_attached_systems(&self, object_id: generals_game_domain::primitives::ObjectID) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                manager.destroy_attached_systems(object_id);
            }
        }
    }

    fn set_particle_system_lifetime(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        frames: generals_game_domain::primitives::UnsignedInt,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_system_lifetime(frames);
                }
            }
        }
    }
    fn set_particle_lifetime_range(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        min: f32,
        max: f32,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_lifetime_range(min, max);
                }
            }
        }
    }

    fn set_particle_system_initial_delay(
        &self,
        system_id: generals_game_domain::primitives::ParticleSystemId,
        frames: generals_game_domain::primitives::UnsignedInt,
    ) {
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                if let Some(system) = manager.find_particle_system_mut(system_id) {
                    system.set_initial_delay(frames);
                }
            }
        }
    }
}

pub fn register_particle_system_manager_bridge() {
    let _ =
        gamelogic::helpers::register_particle_system_manager(Arc::new(ParticleSystemManagerBridge));
}

/// Take-guard over the legacy fixture slot.
/// Prefer `with_particle_system_slot_mut` when the borrow can stay scoped.
pub struct ParticleSlotGuard {
    slot: Option<ParticleSystemManager>,
}

impl std::ops::Deref for ParticleSlotGuard {
    type Target = Option<ParticleSystemManager>;
    fn deref(&self) -> &Self::Target {
        &self.slot
    }
}

impl std::ops::DerefMut for ParticleSlotGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.slot
    }
}

impl Drop for ParticleSlotGuard {
    fn drop(&mut self) {
        let taken = self.slot.take();
        let _ = with_particle_system_slot_mut(|slot| {
            // Only restore when the fixture still owns the slot (nested takes
            // leave None here and the outer guard's Drop writes last).
            if slot.is_none() {
                *slot = taken;
            } else if taken.is_some() {
                // Nested get_* while an outer guard is live — prefer the
                // outer owner's value and drop this inner snapshot.
                drop(taken);
            }
        });
    }
}

/// Get a take-guard over the fixture slot.
pub fn get_particle_system_manager() -> Result<ParticleSlotGuard, ParticleSystemError> {
    get_particle_system_manager_mut()
}

/// Get mutable reference to the particle slot (take-guard).
pub fn get_particle_system_manager_mut() -> Result<ParticleSlotGuard, ParticleSystemError> {
    with_particle_system_slot_mut(|slot| ParticleSlotGuard {
        slot: slot.take(),
    })
}
